mod error;
pub mod member;
mod world;

use jiff::Timestamp;
use serde::Serialize;

pub use error::{Error, Result};

pub trait Report: Serialize {
    const TEMPLATE: &'static str;

    fn generated_at(&self) -> Timestamp;
}

pub fn render<R: Report>(report: &R) -> Result<Vec<u8>> {
    world::render(R::TEMPLATE, data_json(report)?, report.generated_at())
}

pub fn data_json<R: Report>(report: &R) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(report)?)
}
