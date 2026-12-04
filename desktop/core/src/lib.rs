//! Monterrey Desktop's core: the local library (EPUB, PDF, CBZ, CBR), and the local
//! API that lets the web reader (`web/`) run against it as if it were the server.

pub mod api;
pub mod comic;
pub mod discovery;
pub mod epub;
pub mod images;
pub mod model;
pub mod pdf;
pub mod remote;
pub mod server;
pub mod store;
pub mod util;

pub use api::{Core, Request, Response};
pub use server::{MemorySecrets, Secrets};
pub use store::Store;
