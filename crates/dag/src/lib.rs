//! Content-defined segmentation, and the graph that says how leaves form the file.

pub mod chunk;
mod graph;

pub use graph::{Atom, Expand, Graph, Piece};
