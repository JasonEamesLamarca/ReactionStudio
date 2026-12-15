//! Recording sessions: the event journal (single source of truth), clocks and the
//! composite timeline reconstructed from the journal.
pub mod capture;
pub mod clock;
pub mod journal;
pub mod record;
pub mod sim;
pub mod timeline;
