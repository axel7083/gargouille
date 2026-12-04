//! A prompt's blocks as ACP v2 content blocks: binary data as base64, MIME types where ACP
//! requires them. Checked first, whole, against what the agent advertised: nothing of a prompt
//! refused is ever built, let alone sent.

use agent_client_protocol::v2::schema::{
    AudioContent, BlobResourceContents, ContentBlock, EmbeddedResource, EmbeddedResourceResource, ImageContent,
    MediaType, ResourceLink, TextContent, TextResourceContents,
};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gargouille_model::agent::{PromptContent, PromptError, PromptSupport, ResourceBody};

/// `prompt` as content blocks, in order, when the agent takes it all
/// ([`PromptSupport::accepts`]).
pub(crate) fn blocks(support: PromptSupport, prompt: &[PromptContent]) -> Result<Vec<ContentBlock>, PromptError> {
    support.accepts(prompt)?;
    Ok(prompt.iter().map(block).collect())
}

fn block(content: &PromptContent) -> ContentBlock {
    match content {
        PromptContent::Text(text) => ContentBlock::Text(TextContent::new(text.clone())),
        PromptContent::ResourceLink {
            uri,
            name,
            mime_type,
            title,
            description,
            size,
        } => ContentBlock::ResourceLink(
            ResourceLink::new(name.clone(), uri.clone())
                .mime_type(mime_type.as_ref().map(MediaType::from))
                .title(title.clone())
                .description(description.clone())
                .size(*size),
        ),
        PromptContent::Image { data, mime_type, uri } => {
            ContentBlock::Image(ImageContent::new(STANDARD.encode(data.as_bytes()), mime_type.clone()).uri(uri.clone()))
        }
        PromptContent::Audio { data, mime_type } => {
            ContentBlock::Audio(AudioContent::new(STANDARD.encode(data.as_bytes()), mime_type.clone()))
        }
        PromptContent::Resource { uri, mime_type, body } => {
            let resource = match body {
                ResourceBody::Text(text) => EmbeddedResourceResource::TextResourceContents(
                    TextResourceContents::new(text.clone(), uri.clone())
                        .mime_type(mime_type.as_ref().map(MediaType::from)),
                ),
                ResourceBody::Blob(data) => EmbeddedResourceResource::BlobResourceContents(
                    BlobResourceContents::new(STANDARD.encode(data.as_bytes()), uri.clone())
                        .mime_type(mime_type.as_ref().map(MediaType::from)),
                ),
            };
            ContentBlock::Resource(EmbeddedResource::new(resource))
        }
    }
}
