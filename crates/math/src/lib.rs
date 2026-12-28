//! Procedural representations: a closed set of deterministic generators, and reversible
//! prediction transforms whose residual is coded elsewhere.

pub mod generator;
pub mod transform;

pub use generator::{Generator, Program, covered, find};
pub use transform::Transform;
