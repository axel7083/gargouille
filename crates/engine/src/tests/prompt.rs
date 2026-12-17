//! What goes into a prompt through the engine, against the fake agent as a process: the blocks
//! the agent takes sent and stored (their payloads apart, read on demand), and a prompt holding
//! what it does not take refused: nothing sent, nothing stored, no system prompt marked sent. A
//! session's system prompt sent before a prompt's text counts as sent once the agent took that
//! prompt: one it failed or refused leaves it to the next, also after a restart.

use futures::executor::block_on;
use gargouille_model::agent::{
    Entry, MessageRole, PromptBlock, PromptContent, PromptError, PromptKind, PromptSupport, SessionKey, StartOptions,
    SystemPromptSent, TranscriptEntry, Unsupported, Window,
};
use serde_json::{Value, json};

use super::{TempDir, start_with_fake_agent};
use crate::{Engine, Error};

fn start(engine: &Engine, dir: &TempDir, system_prompt: Option<&str>) -> SessionKey {
    let options = StartOptions {
        system_prompt: system_prompt.map(str::to_owned),
        ..StartOptions::default()
    };
    block_on(engine.start_session("fake".into(), dir.0.clone(), options)).unwrap()
}

fn entries(engine: &Engine, key: SessionKey) -> Vec<TranscriptEntry> {
    block_on(engine.session_window(key, Window::Last(100)))
        .unwrap()
        .unwrap()
        .entries
}

/// The agent's last message.
fn last_said(engine: &Engine, key: SessionKey) -> String {
    entries(engine, key)
        .into_iter()
        .rev()
        .find_map(|entry| match entry.entry {
            Entry::Message {
                role: MessageRole::Agent,
                text,
                ..
            } => Some(text),
            _ => None,
        })
        .unwrap()
}

fn prompts(engine: &Engine, key: SessionKey) -> Vec<String> {
    block_on(engine.prompt_text(key, "prompts".into())).unwrap();
    serde_json::from_str(&last_said(engine, key)).unwrap()
}

/// The fake agent's hash of what a block held.
fn fnv(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

fn picture() -> Vec<u8> {
    (0..=u8::MAX)
        .cycle()
        .take(20_000)
        .map(|byte| byte.wrapping_mul(7))
        .collect()
}

fn image(bytes: &[u8]) -> PromptContent {
    PromptContent::Image {
        data: bytes.into(),
        mime_type: "image/png".into(),
        uri: None,
    }
}

fn link() -> PromptContent {
    PromptContent::ResourceLink {
        uri: "https://github.com/acme/widget/issues/12".into(),
        name: "acme/widget#12".into(),
        mime_type: None,
        title: None,
        description: None,
        size: None,
    }
}

#[test]
fn an_image_and_a_link_are_sent_stored_and_the_image_read_on_demand() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image"]);
    let key = start(&engine, &dir, None);
    assert_eq!(
        block_on(engine.prompt_support(key)).unwrap(),
        PromptSupport {
            image: true,
            ..PromptSupport::default()
        }
    );
    let bytes = picture();
    let prompt = vec![PromptContent::Text("content".into()), image(&bytes), link()];

    block_on(engine.prompt(key, prompt.clone())).unwrap();

    let said: Value = serde_json::from_str(&last_said(&engine, key)).unwrap();
    assert_eq!(
        said[1],
        json!({ "type": "image", "mimeType": "image/png", "uri": null, "data": { "bytes": bytes.len(), "fnv": fnv(&bytes) } })
    );
    assert_eq!(said[2]["uri"], json!("https://github.com/acme/widget/issues/12"));
    let entry = entries(&engine, key).remove(0);
    assert_eq!(
        entry.entry,
        Entry::Message {
            role: MessageRole::User,
            id: None,
            text: "content".into(),
            content: prompt.iter().map(PromptContent::block).collect(),
        }
    );
    assert!(
        matches!(&entry.entry, Entry::Message { content, .. } if matches!(content[1], PromptBlock::Image { bytes: 20_000, .. }))
    );
    assert_eq!(
        block_on(engine.prompt_content(key, entry.seq, 1)).unwrap(),
        Some(image(&bytes))
    );
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn a_prompt_the_agent_does_not_take_is_refused_unsent_unstored_and_marks_no_system_prompt_sent() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    // The agent takes no system prompt: it would go before the first prompt's text.
    let key = start(&engine, &dir, Some("Be brief."));
    let support = block_on(engine.prompt_support(key)).unwrap();
    let prompt = vec![PromptContent::Text("look".into()), image(&picture()), link()];
    // The app can tell the user before sending.
    assert_eq!(
        support.check(&prompt),
        Err(vec![Unsupported {
            index: 1,
            kind: PromptKind::Image
        }])
    );

    let refused = block_on(engine.prompt(key, prompt));

    assert!(
        matches!(&refused, Err(Error::Prompt(PromptError::Unsupported(blocks))) if blocks.len() == 1),
        "{refused:?}"
    );
    assert_eq!(entries(&engine, key), []);
    let summary = block_on(engine.session(key)).unwrap().unwrap().summary;
    assert_eq!(summary.system_prompt_sent, None);
    // The system prompt goes with the first prompt sent; the refused one never arrived.
    block_on(engine.prompt_text(key, "hello".into())).unwrap();
    assert_eq!(prompts(&engine, key), [instructed("hello"), "prompts".to_owned()]);
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn the_system_prompt_goes_before_a_prompt_starting_with_an_image() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image"]);
    let key = start(&engine, &dir, Some("Be brief."));

    block_on(engine.prompt(key, vec![image(b"png"), PromptContent::Text("what is it?".into())])).unwrap();

    // The instructions are a block of their own, before the image (the fake agent says a
    // prompt's text blocks one after the other); the next prompt goes without them.
    let expected = crate::agents::instructions::system_prompt(false, Some("Be brief."), None).unwrap();
    assert_eq!(
        prompts(&engine, key),
        [
            format!("Instructions for this session:\n\n{expected}what is it?"),
            "prompts".to_owned()
        ]
    );
    let summary = block_on(engine.session(key)).unwrap().unwrap().summary;
    assert_eq!(summary.system_prompt_sent, Some(SystemPromptSent::Prompt));
    // The transcript has the user's prompt only.
    assert!(matches!(
        &entries(&engine, key)[0].entry,
        Entry::Message { text, content, .. } if text == "what is it?" && content.len() == 2
    ));
    block_on(engine.close_session(key)).unwrap();
}

/// The instructions before `words`, as sent to an agent taking no system prompt.
fn instructed(words: &str) -> String {
    let expected = crate::agents::instructions::system_prompt(false, Some("Be brief."), None).unwrap();
    format!("Instructions for this session:\n\n{expected}\n\n---\n\n{words}")
}

fn system_prompt_sent(engine: &Engine, key: SessionKey) -> Option<SystemPromptSent> {
    block_on(engine.session(key))
        .unwrap()
        .unwrap()
        .summary
        .system_prompt_sent
}

/// The agent answered the first prompt with an error, then refused the second: the session's
/// instructions go with each until a prompt it took, then not again.
#[test]
fn the_system_prompt_goes_again_after_a_first_prompt_failed_or_refused() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let key = start(&engine, &dir, Some("Be brief."));

    assert!(block_on(engine.prompt_text(key, "fail".into())).is_err());
    assert_eq!(system_prompt_sent(&engine, key), None);
    let refused = block_on(engine.prompt_text(key, "refusal".into())).unwrap();
    assert_eq!(refused, gargouille_model::agent::StopReason::Refusal);
    assert_eq!(system_prompt_sent(&engine, key), None);
    block_on(engine.prompt_text(key, "hello".into())).unwrap();

    assert_eq!(system_prompt_sent(&engine, key), Some(SystemPromptSent::Prompt));
    assert_eq!(
        prompts(&engine, key),
        [
            instructed("fail"),
            instructed("refusal"),
            instructed("hello"),
            "prompts".to_owned()
        ]
    );
    block_on(engine.close_session(key)).unwrap();
}

/// The agent's process ended during the first prompt, then Gargouille restarted: the resumed
/// session's next prompt carries the instructions.
#[test]
fn the_system_prompt_goes_again_after_a_first_prompt_lost_with_its_agent_and_a_restart() {
    let dir = TempDir::new();
    let state = dir.0.join("fake-state.json").display().to_string();
    let args = ["--state", state.as_str(), "--resume"];
    let engine = start_with_fake_agent(&dir, &args);
    let key = start(&engine, &dir, Some("Be brief."));
    assert!(block_on(engine.prompt_text(key, "crash".into())).is_err());
    drop(engine);

    let engine = start_with_fake_agent(&dir, &args);
    assert_eq!(system_prompt_sent(&engine, key), None);
    block_on(engine.resume_session(key)).unwrap();
    block_on(engine.prompt_text(key, "hello".into())).unwrap();

    let sent = prompts(&engine, key);
    assert_eq!(sent[sent.len() - 2..], [instructed("hello"), "prompts".to_owned()]);
    assert_eq!(system_prompt_sent(&engine, key), Some(SystemPromptSent::Prompt));
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn a_prompt_too_large_is_refused_unstored() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image"]);
    let key = start(&engine, &dir, None);

    let refused = block_on(engine.prompt(key, vec![image(&vec![0; gargouille_model::agent::MAX_BLOCK_BYTES + 1])]));

    assert!(
        matches!(refused, Err(Error::Prompt(PromptError::BlockTooLarge { index: 0, .. }))),
        "{refused:?}"
    );
    assert_eq!(entries(&engine, key), []);
    block_on(engine.close_session(key)).unwrap();
}
