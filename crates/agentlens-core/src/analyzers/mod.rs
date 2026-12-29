//! Analyzers turn normalized events into reports. They never see raw client data.

pub mod advice;
pub mod budget;
pub mod calls;
pub mod compare;
pub mod context;
pub mod cost;
pub mod cost_without;
pub mod efficiency;
pub mod flow;
pub mod live;
pub mod resources;
pub mod skills;
pub mod timeline;
pub mod tips;
pub mod trend;
pub mod unused;
