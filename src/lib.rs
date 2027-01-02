//! Let a person's AI assistant use your app, under rules your app enforces.
//!
//! You declare **actions** and hand over your **state**. This crate adds the command line, a local
//! MCP server, permissions, undo, history, an activity list and protection against overwriting the
//! person's own changes. There is no network code and no helper program: the assistant starts your
//! own executable a second time.
//!
//! It works for apps that keep their state on disk ([`Saved`]) and for those that keep it only in the
//! memory of their window ([`Memory`]).
//!
//! What it does not do: it cannot protect against another program running as the same user, and the
//! name an assistant gives is only what it claims to be.
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod action;
mod chat;
mod cli;
mod console;
mod desk;
mod diff;
mod fail;
mod files;
mod follow;
mod mailbox;
mod mcp;
mod memory;
mod options;
mod panel;
mod part;
mod port;
mod requests;
mod saved;
mod state;
mod store;
mod util;
mod words;

pub use action::{
    Action, Arg, Ask, Asked, Call, Change, IntoRequest, Read, ask, change, person_only, read,
};
pub use console::Console;
pub use desk::{Activity, Connection, Desk, HistoryEntry, Mark, UndoInfo};
pub use fail::Fail;
pub use mcp::Session;
pub use memory::Memory;
pub use options::{Access, Follow, History, Options, RevisionCheck};
pub use panel::Panel;
pub use part::Part;
pub use port::{Builder, Caller, Done, Port};
pub use requests::{Answer, Block, Request, RequestInfo};
pub use saved::Saved;
pub use state::{Phase, Revision, State, Status};
pub use store::Store;
pub use util::visible;

/// Used in every signature that takes or returns JSON.
pub use serde_json;

/// The code in the guide has to compile too.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Guide;
#[cfg(doctest)]
#[doc = include_str!("../docs/memory.md")]
struct GuideMemory;
#[cfg(doctest)]
#[doc = include_str!("../docs/own-rules.md")]
struct GuideOwnRules;
#[cfg(doctest)]
#[doc = include_str!("../docs/panel.md")]
struct GuidePanel;
#[cfg(doctest)]
#[doc = include_str!("../docs/start.md")]
struct GuideStart;
