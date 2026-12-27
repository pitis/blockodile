//! `blockodile` in Rust. So far only the part that has to be fast and must not fail open: the
//! policy hook. It is a port of the TypeScript CLI beside it, which stays the installed one.

pub mod agents;
pub mod crash;
pub mod disk;
pub mod evaluate;
pub mod files;
pub mod glob;
pub mod hook;
pub mod js;
pub mod local;
pub mod minimatch;
pub mod policy;
pub mod programs;
pub mod secrets;
pub mod shell;
