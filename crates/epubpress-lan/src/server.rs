use epubpress_core::escape_xml;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path as AxumPath, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use tokio::sync::oneshot;

use crate::opds::{list_catalog_books, render_opds_feed};

#[derive(Clone)]
struct AppState {
    library_dir: Arc<PathBuf>,
}

pub fn build_router(library_dir: PathBuf) -> Router {
    let state = AppState {
        library_dir: Arc::new(library_dir),
    };
    Router::new()
        .route("/", get(index_eink_html))
        .route("/opds", get(opds_feed))
        .route("/download/{filename}", get(download_book))
        .with_state(state)
}

async fn index_eink_html(State(state): State<AppState>) -> Html<String> {
    let books = list_catalog_books(&state.library_dir);
    let mut rows = String::new();
    for b in books {
        let esc = escape_xml(&b.file_name);
        rows.push_str(&format!(
            "<li><a href=\"/download/{esc}\" style=\"font-size:22px;color:#000\">{esc}</a></li>\n"
        ));
    }
    Html(format!(
        r#"<!DOCTYPE html>
<html lang="vi"><head><meta charset="utf-8"><title>EpubPress LAN — Boox Savi 6S</title>
<style>body{{background:#fff;color:#000;font-family:serif;margin:24px}}li{{margin:14px 0}}</style>
</head><body><h1>EpubPress — Tải sách về Boox Savi 6S</h1><p><a href="/opds">OPDS 1.2 Catalog Feed</a></p><ul>{rows}</ul></body></html>"#
    ))
}

async fn opds_feed(State(state): State<AppState>) -> Response {
    let books = list_catalog_books(&state.library_dir);
    let xml = render_opds_feed(&books);
    (
        [(
            header::CONTENT_TYPE,
            "application/atom+xml;profile=opds-catalog;kind=acquisition;charset=utf-8",
        )],
        xml,
    )
        .into_response()
}

async fn download_book(
    State(state): State<AppState>,
    AxumPath(filename): AxumPath<String>,
) -> Response {
    if filename.contains("..") || filename.contains('/') || filename.contains('\\') {
        return (StatusCode::BAD_REQUEST, "Invalid filename").into_response();
    }
    let full = state.library_dir.join(&filename);
    match tokio::fs::read(&full).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "application/octet-stream"),
                (header::CONTENT_DISPOSITION, "attachment"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

pub async fn serve_lan(
    library_dir: PathBuf,
    port: u16,
    shutdown_rx: oneshot::Receiver<()>,
) -> std::io::Result<()> {
    let app = build_router(library_dir);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        })
        .await
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use tempfile::tempdir;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn lan_endpoints_and_path_traversal_guard() {
        let dir = tempdir().unwrap();
        std::fs::write(dir.path().join("sach.epub"), b"epub-bytes").unwrap();
        let app = build_router(dir.path().to_path_buf());

        let resp_root = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp_root.status(), StatusCode::OK);

        let resp_opds = app
            .clone()
            .oneshot(Request::builder().uri("/opds").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp_opds.status(), StatusCode::OK);
        assert!(resp_opds.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("application/atom+xml"));

        let resp_bad = app
            .oneshot(
                Request::builder()
                    .uri("/download/..%2Fsecret.txt")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_bad.status(), StatusCode::BAD_REQUEST);
    }
}
