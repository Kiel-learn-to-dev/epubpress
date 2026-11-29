pub mod opds;
pub mod server;

pub use opds::render_opds_feed;
pub use server::{build_router, serve_lan};
