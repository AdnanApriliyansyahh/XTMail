//! Isi email dan gambar sisipannya, dilayani dari origin tersendiri untuk iframe `sandbox`.

use mail_core::{Mail, html::Document};
use tauri::{
    Manager, Runtime, UriSchemeContext, UriSchemeResponder,
    http::{Request, Response, StatusCode},
};

use crate::AppState;

type Reply = Response<Vec<u8>>;

pub fn handle<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let mail = context.app_handle().state::<AppState>().mail();
    let path = request.uri().path().to_owned();
    tauri::async_runtime::spawn(async move {
        let reply = match mail {
            Ok(mail) => respond(&mail, &path).await,
            Err(_) => None,
        };
        responder.respond(reply.unwrap_or_else(|| {
            build(StatusCode::NOT_FOUND, "text/plain", "default-src 'none'", Vec::new())
        }));
    });
}

async fn respond(mail: &Mail, path: &str) -> Option<Reply> {
    let (kind, id) = path.strip_prefix('/')?.split_once('/')?;
    let id = id.parse().ok()?;
    match kind {
        "message" => page(mail.document(id).ok()?),
        "draft" => page(mail.draft_preview(id, false).ok()?),
        "draft-remote" => page(mail.draft_preview(id, true).ok()?),
        "campaign" => page(mail.campaign_preview(id, false).ok()?),
        "campaign-remote" => page(mail.campaign_preview(id, true).ok()?),
        "draft-image" => {
            let (mime, content) = mail.draft_image(id).ok()?;
            Some(build(StatusCode::OK, &mime, "default-src 'none'", content))
        }
        "image" => {
            let (mime, content) = mail.inline_image(id).await.ok()?;
            Some(build(StatusCode::OK, &mime, "default-src 'none'", content))
        }
        _ => None,
    }
}

fn page(Document { html, csp }: Document) -> Option<Reply> {
    Some(build(StatusCode::OK, "text/html; charset=utf-8", &csp, html.into_bytes()))
}

fn build(status: StatusCode, mime: &str, csp: &str, body: Vec<u8>) -> Reply {
    Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Content-Security-Policy", csp)
        .header("Referrer-Policy", "no-referrer")
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .body(body)
        .expect("header selalu valid")
}
