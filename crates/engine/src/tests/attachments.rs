//! A prompt's attachments through the engine ([`Engine::send`]), against the fake agent as a
//! process: each goes as the block the agent's `promptCapabilities` allow (an image, a file
//! embedded, else a link to it), what cannot go is refused whole, unsent and unstored, never
//! dropped; what was sent is stored and read back after a restart.

use futures::executor::block_on;
use gargouille_model::agent::{
    Attachment, AttachmentError, Entry, MAX_ATTACHMENT_BYTES, MessageRole, PromptBlock, PromptContent, ResourceBody,
    SessionKey, StartOptions, TranscriptEntry, Window, file_uri,
};
use serde_json::{Value, json};

use super::{TempDir, start_with_fake_agent};
use crate::{Engine, Error};

fn start(engine: &Engine, dir: &TempDir) -> SessionKey {
    block_on(engine.start_session("fake".into(), dir.0.clone(), StartOptions::default())).unwrap()
}

fn entries(engine: &Engine, key: SessionKey) -> Vec<TranscriptEntry> {
    block_on(engine.session_window(key, Window::Last(100)))
        .unwrap()
        .unwrap()
        .entries
}

/// What the fake agent said the last prompt held (its first text was `content`), block by block.
fn said(engine: &Engine, key: SessionKey) -> Vec<Value> {
    let text = entries(engine, key)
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
        .unwrap();
    serde_json::from_str(&text).unwrap()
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
        .take(5_000)
        .map(|byte| byte.wrapping_mul(7))
        .collect()
}

fn pasted(bytes: &[u8]) -> Attachment {
    Attachment::Image {
        data: bytes.into(),
        mime_type: "image/png".into(),
    }
}

/// A file written in `dir`, attached.
fn file(dir: &TempDir, name: &str, bytes: &[u8]) -> Attachment {
    let path = dir.0.join("attached").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    Attachment::File { path }
}

fn uri(dir: &TempDir, name: &str) -> String {
    file_uri(&dir.0.join("attached").join(name)).unwrap()
}

#[test]
fn to_an_agent_taking_images_and_embedded_context_each_goes_whole() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image", "--embedded-context"]);
    let key = start(&engine, &dir);
    let bytes = picture();
    let binary = [0_u8, 159, 146, 150, 255];
    let attachments = vec![
        pasted(&bytes),
        file(&dir, "shot.png", &bytes),
        file(&dir, "notes.md", "# Bug\n\nIt crashes.".as_bytes()),
        file(&dir, "dump.bin", &binary),
    ];

    block_on(engine.send(key, "content".into(), attachments)).unwrap();

    let data = |bytes: &[u8]| json!({ "bytes": bytes.len(), "fnv": fnv(bytes) });
    assert_eq!(
        said(&engine, key),
        [
            json!({ "type": "text", "text": "content" }),
            json!({ "type": "image", "mimeType": "image/png", "uri": null, "data": data(&bytes) }),
            json!({ "type": "image", "mimeType": "image/png", "uri": uri(&dir, "shot.png"), "data": data(&bytes) }),
            json!({ "type": "resource", "uri": uri(&dir, "notes.md"), "mimeType": "text/markdown",
                    "text": data("# Bug\n\nIt crashes.".as_bytes()) }),
            json!({ "type": "resource", "uri": uri(&dir, "dump.bin"), "mimeType": null, "blob": data(&binary) }),
        ]
    );
    let Entry::Message {
        role, text, content, ..
    } = &entries(&engine, key)[0].entry
    else {
        panic!("the prompt first");
    };
    assert_eq!((role, text.as_str()), (&MessageRole::User, "content"));
    assert!(matches!(
        content.as_slice(),
        [
            PromptBlock::Text(_),
            PromptBlock::Image { uri: None, .. },
            PromptBlock::Image { uri: Some(_), .. },
            PromptBlock::Resource { text: true, .. },
            PromptBlock::Resource {
                text: false,
                bytes: 5,
                ..
            },
        ]
    ));
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn to_an_agent_taking_neither_files_go_as_links() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let key = start(&engine, &dir);
    let bytes = picture();
    let attachments = vec![file(&dir, "shot.png", &bytes), file(&dir, "notes.md", b"# Bug")];

    block_on(engine.send(key, "content".into(), attachments)).unwrap();

    let link = |name: &str, mime: &str, size: usize| {
        json!({ "type": "resource_link", "uri": uri(&dir, name), "name": name, "mimeType": mime,
                "title": null, "description": null, "size": size })
    };
    assert_eq!(
        said(&engine, key),
        [
            json!({ "type": "text", "text": "content" }),
            link("shot.png", "image/png", bytes.len()),
            link("notes.md", "text/markdown", 5),
        ]
    );
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn a_pasted_image_to_an_agent_not_taking_images_is_refused_unsent_unstored() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--embedded-context"]);
    let key = start(&engine, &dir);

    let refused = block_on(engine.send(
        key,
        "look".into(),
        vec![file(&dir, "notes.md", b"# Bug"), pasted(&picture())],
    ));

    assert!(
        matches!(
            refused,
            Err(Error::Attachment(AttachmentError::Unsupported { index: 1 }))
        ),
        "{refused:?}"
    );
    assert_eq!(entries(&engine, key), []);
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn what_is_sent_is_stored_and_read_back_after_a_restart() {
    let dir = TempDir::new();
    let flags = ["--image", "--embedded-context"];
    let engine = start_with_fake_agent(&dir, &flags);
    let key = start(&engine, &dir);
    let bytes = picture();
    // No text: the attachments alone.
    block_on(engine.send(key, "  ".into(), vec![pasted(&bytes), file(&dir, "notes.md", b"# Bug")])).unwrap();
    drop(engine);
    // The file changes meanwhile: the transcript keeps what was sent.
    std::fs::write(dir.0.join("attached").join("notes.md"), b"# Fixed").unwrap();

    let engine = start_with_fake_agent(&dir, &flags);
    let entry = entries(&engine, key).remove(0);
    assert!(matches!(
        &entry.entry,
        Entry::Message { role: MessageRole::User, content, .. } if content.len() == 2
    ));
    assert_eq!(
        block_on(engine.prompt_content(key, entry.seq, 0)).unwrap(),
        Some(PromptContent::Image {
            data: bytes.as_slice().into(),
            mime_type: "image/png".into(),
            uri: None,
        })
    );
    assert_eq!(
        block_on(engine.prompt_content(key, entry.seq, 1)).unwrap(),
        Some(PromptContent::Resource {
            uri: uri(&dir, "notes.md"),
            mime_type: Some("text/markdown".into()),
            body: ResourceBody::Text("# Bug".into()),
        })
    );
}

#[test]
fn an_attachment_over_the_limit_or_unreadable_is_refused_unstored() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image", "--embedded-context"]);
    let key = start(&engine, &dir);
    let large = vec![b'a'; MAX_ATTACHMENT_BYTES + 1];
    let refused = |attachment: Attachment| block_on(engine.send(key, "look".into(), vec![attachment])).unwrap_err();

    assert!(matches!(
        refused(pasted(&large)),
        Error::Attachment(AttachmentError::TooLarge { index: 0, .. })
    ));
    assert!(matches!(
        refused(file(&dir, "large.txt", &large)),
        Error::Attachment(AttachmentError::TooLarge { index: 0, .. })
    ));
    assert!(matches!(
        refused(Attachment::File {
            path: dir.0.join("gone.md")
        }),
        Error::Attachment(AttachmentError::Unreadable { index: 0, .. })
    ));
    assert!(matches!(
        refused(Attachment::File { path: dir.0.clone() }),
        Error::Attachment(AttachmentError::Unreadable { index: 0, .. })
    ));
    assert!(matches!(
        refused(Attachment::File {
            path: "notes.md".into()
        }),
        Error::Attachment(AttachmentError::NotAbsolute { index: 0, .. })
    ));
    assert_eq!(entries(&engine, key), []);
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn a_file_too_large_to_embed_goes_as_a_link_to_an_agent_taking_links_only() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &[]);
    let key = start(&engine, &dir);
    let large = vec![b'a'; MAX_ATTACHMENT_BYTES + 1];

    block_on(engine.send(key, "content".into(), vec![file(&dir, "large.txt", &large)])).unwrap();

    // A link is not read: its size does not count.
    assert_eq!(said(&engine, key)[1]["size"], json!(large.len()));
    block_on(engine.close_session(key)).unwrap();
}
