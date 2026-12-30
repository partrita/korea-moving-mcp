//! korea-moving-mcp — MCP server that turns one Korean move-in address into a
//! decision-ready report (official real-transaction prices, nearby transit,
//! nearby schools, move-in checklist).
//!
//! Pure Rust, zero crate dependencies. See README.md and docs/ for the data
//! sources, design decisions and tool reference.

pub mod adapters;
pub mod error;
pub mod json;
pub mod mcp;
pub mod report;
pub mod tools;
pub mod util;
