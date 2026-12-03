//! Between the client and the agent: every line passes through unchanged, and is written to the
//! tape with who sent it and when.

use std::sync::{Arc, Mutex};

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::task::JoinHandle;

use crate::lock;
use crate::recording::{Line, Side};

/// The messages that went through, in the order seen.
#[derive(Debug)]
pub(crate) struct Tape {
    start: tokio::time::Instant,
    lines: Mutex<Vec<Line>>,
    /// Lines that were not JSON: passed on, not recorded.
    skipped: Mutex<Vec<String>>,
}

impl Tape {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            start: tokio::time::Instant::now(),
            lines: Mutex::new(Vec::new()),
            skipped: Mutex::new(Vec::new()),
        })
    }

    fn record(&self, from: Side, line: &str) {
        match serde_json::from_str(line) {
            Ok(message) => lock(&self.lines).push(Line {
                from,
                ms: u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX),
                message,
            }),
            Err(_) => lock(&self.skipped).push(line.to_owned()),
        }
    }

    /// The messages so far, and the lines that were not messages.
    pub(crate) fn take(&self) -> (Vec<Line>, Vec<String>) {
        (
            std::mem::take(&mut *lock(&self.lines)),
            std::mem::take(&mut *lock(&self.skipped)),
        )
    }
}

/// The client's ends of a tee.
pub(crate) struct Tee {
    /// What the agent writes.
    pub(crate) reader: ReadHalf<DuplexStream>,
    /// To the agent; shutting it down closes the agent's input.
    pub(crate) writer: WriteHalf<DuplexStream>,
    /// Ends once both directions closed.
    pub(crate) done: JoinHandle<()>,
}

/// Puts a tee between a client and the agent reading `agent_input` and writing `agent_output`.
pub(crate) fn tee<R, W>(agent_output: R, agent_input: W, tape: &Arc<Tape>) -> Tee
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let (client, middle) = tokio::io::duplex(1 << 20);
    let (from_client, to_client) = tokio::io::split(middle);
    let (reader, writer) = tokio::io::split(client);
    let upstream = tokio::spawn(pass(from_client, agent_input, Side::Client, Arc::clone(tape)));
    let downstream = tokio::spawn(pass(agent_output, to_client, Side::Agent, Arc::clone(tape)));
    let done = tokio::spawn(async move {
        let _ = tokio::join!(upstream, downstream);
    });
    Tee { reader, writer, done }
}

/// Copies lines from `reader` to `writer` until `reader` ends, then closes `writer`.
async fn pass<R, W>(reader: R, mut writer: W, from: Side, tape: Arc<Tape>)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = line.trim_end_matches(['\n', '\r']);
        if !text.trim().is_empty() {
            tape.record(from, text);
        }
        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
            break;
        }
    }
    let _ = writer.shutdown().await;
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncReadExt;

    use super::*;

    #[tokio::test]
    async fn lines_pass_unchanged_both_ways_and_are_recorded_in_order() {
        let (agent, agent_end) = tokio::io::duplex(1024);
        let (agent_output, agent_input) = tokio::io::split(agent_end);
        let tape = Tape::new();
        let Tee {
            mut reader,
            mut writer,
            done,
        } = tee(agent_output, agent_input, &tape);
        let (mut agent_reads, mut agent_writes) = tokio::io::split(agent);

        writer
            .write_all(b"{\"id\":0,\"method\":\"initialize\"}\n")
            .await
            .unwrap();
        let mut received = vec![0; 31];
        agent_reads.read_exact(&mut received).await.unwrap();
        assert_eq!(received, b"{\"id\":0,\"method\":\"initialize\"}\n");

        agent_writes
            .write_all(b"not json\n{\"id\":0,\"result\":{}}\n")
            .await
            .unwrap();
        let mut received = vec![0; 30];
        reader.read_exact(&mut received).await.unwrap();
        assert_eq!(received, b"not json\n{\"id\":0,\"result\":{}}\n");

        // The client hangs up: the agent's input closes, then the agent's output.
        writer.shutdown().await.unwrap();
        let mut rest = Vec::new();
        agent_reads.read_to_end(&mut rest).await.unwrap();
        assert_eq!(rest, b"");
        agent_writes.shutdown().await.unwrap();
        done.await.unwrap();

        let (lines, skipped) = tape.take();
        let lines: Vec<_> = lines.into_iter().map(|line| (line.from, line.message)).collect();
        assert_eq!(
            lines,
            [
                (Side::Client, serde_json::json!({ "id": 0, "method": "initialize" })),
                (Side::Agent, serde_json::json!({ "id": 0, "result": {} })),
            ]
        );
        assert_eq!(skipped, ["not json"]);
    }
}
