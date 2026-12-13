//! A prompt's attachments through the engine ([`Engine::send`]), against the fake agent as a
//! process: each goes as the block the agent's `promptCapabilities` allow (an image, a file
//! embedded, else a link to it), what cannot go is refused whole, unsent and unstored, never
//! dropped; what was sent is stored and read back after a restart.

use futures::executor::block_on;
use gargouille_model::agent::{
    Attachment, AttachmentError, Entry, MAX_ATTACHMENT_BYTES, MAX_PROMPT_BYTES, MessageRole, PromptBlock,
    PromptContent, ResourceBody, SessionKey, StartOptions, TranscriptEntry, Undeliverable, Window, file_uri,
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

/// A PNG's signature, then bytes.
fn picture() -> Vec<u8> {
    PNG.iter().copied().chain(picture_body()).collect()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn picture_body() -> impl Iterator<Item = u8> {
    (0..=u8::MAX).cycle().take(5_000).map(|byte| byte.wrapping_mul(7))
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
            Err(Error::Attachment(AttachmentError::Undeliverable {
                index: 1,
                why: Undeliverable::ImagesNotTaken
            }))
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

#[test]
fn to_an_agent_taking_images_only_an_image_file_goes_whole_and_any_other_as_a_link() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image"]);
    let key = start(&engine, &dir);
    let bytes = picture();

    block_on(engine.send(
        key,
        "content".into(),
        vec![file(&dir, "shot.png", &bytes), file(&dir, "notes.md", b"# Bug")],
    ))
    .unwrap();

    let said = said(&engine, key);
    assert_eq!(
        said[1],
        json!({ "type": "image", "mimeType": "image/png", "uri": uri(&dir, "shot.png"),
                "data": { "bytes": bytes.len(), "fnv": fnv(&bytes) } })
    );
    assert_eq!(
        (&said[2]["type"], &said[2]["name"]),
        (&json!("resource_link"), &json!("notes.md"))
    );
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn an_image_files_type_is_told_by_its_bytes_and_one_that_is_no_image_goes_as_a_file() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image", "--embedded-context"]);
    let key = start(&engine, &dir);
    let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];

    block_on(engine.send(
        key,
        "content".into(),
        vec![file(&dir, "photo.png", &jpeg), file(&dir, "broken.png", b"")],
    ))
    .unwrap();

    let said = said(&engine, key);
    assert_eq!(
        (&said[1]["type"], &said[1]["mimeType"]),
        (&json!("image"), &json!("image/jpeg"))
    );
    // Not an image whatever its name: embedded as any file.
    assert_eq!(
        said[2],
        json!({ "type": "resource", "uri": uri(&dir, "broken.png"), "mimeType": "image/png",
                "text": { "bytes": 0, "fnv": fnv(b"") } })
    );
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn a_refused_attachment_is_named_by_its_place_among_the_attachments() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image", "--embedded-context"]);
    let key = start(&engine, &dir);
    let send = |attachments| block_on(engine.send(key, "look".into(), attachments)).unwrap_err();

    // An empty image: what ACP requires of a block, checked as the attachment it is.
    assert!(matches!(
        send(vec![file(&dir, "notes.md", b"# Bug"), pasted(b"")]),
        Error::Attachment(AttachmentError::Invalid { index: 1, .. })
    ));
    // An image type models do not commonly take.
    let svg = Attachment::Image {
        data: b"<svg/>".as_slice().into(),
        mime_type: "image/svg+xml".into(),
    };
    assert!(matches!(
        send(vec![svg]),
        Error::Attachment(AttachmentError::Undeliverable {
            index: 0,
            why: Undeliverable::ImageType(_)
        })
    ));
    assert_eq!(entries(&engine, key), []);
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn attachments_past_what_a_prompt_holds_are_refused_before_the_next_is_read() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--embedded-context"]);
    let key = start(&engine, &dir);
    let large = vec![b'a'; MAX_ATTACHMENT_BYTES - 1024];
    let attachments: Vec<Attachment> = (0..5).map(|n| file(&dir, &format!("log{n}.txt"), &large)).collect();
    let fit = MAX_PROMPT_BYTES / MAX_ATTACHMENT_BYTES;

    let refused = block_on(engine.send(key, "look".into(), attachments)).unwrap_err();

    assert!(
        matches!(&refused, Error::Attachment(AttachmentError::PromptTooLarge { index, .. }) if *index == fit),
        "{refused:?}"
    );
    assert_eq!(entries(&engine, key), []);
    block_on(engine.close_session(key)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_without_waiting_for_a_writer() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--image", "--embedded-context"]);
    let key = start(&engine, &dir);
    std::fs::create_dir_all(dir.0.join("attached")).unwrap();
    for name in ["notes.md", "shot.png"] {
        let path = dir.0.join("attached").join(name);
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );

        let refused = block_on(engine.send(key, "look".into(), vec![Attachment::File { path }])).unwrap_err();

        assert!(
            matches!(refused, Error::Attachment(AttachmentError::Unreadable { index: 0, .. })),
            "{refused:?}"
        );
    }
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn blocks_given_with_the_text_go_between_it_and_the_attachments_and_count_in_the_prompt() {
    let dir = TempDir::new();
    let engine = start_with_fake_agent(&dir, &["--embedded-context"]);
    let key = start(&engine, &dir);
    // What a first message gives about its items: a link to the item's page.
    let item = PromptContent::ResourceLink {
        uri: "https://github.com/acme/widget/issues/1".into(),
        name: "acme/widget#1".into(),
        mime_type: None,
        title: None,
        description: None,
        size: None,
    };

    block_on(engine.send_with(
        key,
        "content".into(),
        vec![item],
        vec![file(&dir, "notes.md", b"# Bug")],
    ))
    .unwrap();

    let types: Vec<Value> = said(&engine, key).iter().map(|block| block["type"].clone()).collect();
    assert_eq!(types, ["text", "resource_link", "resource"]);

    // The blocks given take room in the prompt: an attachment past it is refused.
    let large = PromptContent::Text("a".repeat(MAX_PROMPT_BYTES - 16));
    let refused = block_on(engine.send_with(
        key,
        "look".into(),
        vec![large],
        vec![file(&dir, "more.md", &[b'a'; 64])],
    ))
    .unwrap_err();
    assert!(
        matches!(
            &refused,
            Error::Attachment(AttachmentError::PromptTooLarge { index: 0, .. })
        ),
        "{refused:?}"
    );
    block_on(engine.close_session(key)).unwrap();
}

#[test]
fn a_file_is_looked_at_without_being_read_whole_or_waited_on() {
    let dir = TempDir::new();
    let Attachment::File { path: shot } = file(&dir, "shot.png", &picture()) else {
        unreachable!()
    };
    let looked = crate::look_at_file(&shot).unwrap();
    assert_eq!(
        (looked.bytes, looked.image),
        (picture().len() as u64, Some("image/png"))
    );

    // Named as an image, holding none: a file like any other.
    let Attachment::File { path: fake } = file(&dir, "fake.png", b"not an image") else {
        unreachable!()
    };
    assert_eq!(crate::look_at_file(&fake).unwrap().image, None);
    let Attachment::File { path: notes } = file(&dir, "notes.md", b"\x89PNG\r\n\x1a\n") else {
        unreachable!()
    };
    assert_eq!(
        crate::look_at_file(&notes).unwrap().image,
        None,
        "only an image's name is sniffed"
    );

    assert!(crate::look_at_file(&dir.0).is_err(), "a folder is no file");
    assert!(crate::look_at_file(&dir.0.join("gone.png")).is_err());
    #[cfg(unix)]
    {
        let pipe = dir.0.join("attached").join("pipe.png");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            crate::look_at_file(&pipe).is_err(),
            "a named pipe is refused, not waited on"
        );
    }
}
