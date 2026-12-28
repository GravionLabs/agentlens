//! Fails when the bundled price table was not checked for too long. It reads today's date, so only
//! `.github/workflows/price-age.yml` runs it, never `cargo test`:
//! `cargo run -p agentlens-core --example price_age`.

use std::process::ExitCode;

use agentlens_core::prices::PriceTable;

fn main() -> ExitCode {
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    match PriceTable::bundled().check_age(today) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // The `::error::` prefix makes GitHub show the message on the run.
            println!("::error::{message}");
            ExitCode::FAILURE
        }
    }
}
