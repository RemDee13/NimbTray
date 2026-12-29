//! What the user can add to the program: packages of files that are downloaded after a press, and
//! the processes that work with them.
//!
//! Neither is part of the program, and nothing is here before somebody wants it.

mod process;
mod sha256;
mod store;

pub use process::{Process, again, serve};
pub use store::{Find, Installed, Package, Part, Stop, Store, Trouble};
