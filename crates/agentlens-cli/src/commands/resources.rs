use agentlens_core::analyzers::resources::{PeakMemory, ResourceReport};
use agentlens_core::api::{self, Context, Filters};
use agentlens_core::export;
use agentlens_core::model::CpuTime;
use anyhow::{Result, anyhow};

use crate::args::{Format, ResourcesBy};
use crate::output;

const NO_DATA: &str = "No resource data was found: no selected session has resource samples of poimen. Only sessions that ran in a poimen terminal have them.";

/// `512 B`, `1.5 KiB`, `500.0 MiB`, `1.2 GiB`.
fn bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64 / 1024.0;
    let mut unit = "KiB";
    for next in ["MiB", "GiB", "TiB"] {
        // What would print as `1024.0` belongs to the next unit.
        if value < 1023.95 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    format!("{value:.1} {unit}")
}

fn tilde(measured: bool) -> &'static str {
    if measured { "" } else { "~" }
}

/// `1.5 GiB (pss)`, `~…` when a sample behind the peak is estimated, `n/a` without samples.
fn memory(peak: Option<PeakMemory>) -> String {
    peak.map(|p| format!("{}{} ({})", tilde(p.measured), bytes(p.bytes), p.kind.id()))
        .unwrap_or_else(|| "n/a".into())
}

/// `4.5s`, `3m05s`, `1h02m`; `~` marks an estimate, `n/a` no samples.
fn cpu(time: Option<CpuTime>) -> String {
    let Some(t) = time else {
        return "n/a".into();
    };
    // Tenths of a second, so that rounding carries into the minutes.
    let tenths = t.millis.saturating_add(50) / 100;
    let seconds = tenths / 10;
    let text = if seconds >= 3600 {
        format!("{}h{:02}m", seconds / 3600, seconds % 3600 / 60)
    } else if seconds >= 60 {
        format!("{}m{:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}.{}s", tenths % 10)
    };
    format!("{}{text}", tilde(t.measured))
}

fn print_tables(r: &ResourceReport, label: &str, top: usize) {
    let shown = if top == 0 {
        r.rows.len()
    } else {
        top.min(r.rows.len())
    };
    let rows = r
        .rows
        .iter()
        .take(shown)
        .map(|x| {
            vec![
                x.key.clone(),
                output::number(x.sessions),
                output::number(x.sessions_with_data),
                memory(x.peak_memory),
                cpu(x.cpu_time),
                x.samples
                    .map(|s| format!("{}{}", tilde(s.measured), output::number(s.count)))
                    .unwrap_or_else(|| "n/a".into()),
            ]
        })
        .collect();
    println!(
        "{}",
        output::table(
            &[
                label,
                "sessions",
                "with data",
                "peak memory",
                "CPU time",
                "samples"
            ],
            rows,
            1
        )
    );
    if shown < r.rows.len() {
        println!(
            "{} more rows; use --top 0, --format json or csv to see them all.",
            r.rows.len() - shown
        );
    }
    println!("\nCommands with the highest peak memory");
    let rows = r
        .commands
        .iter()
        .map(|c| {
            vec![
                c.command.clone(),
                output::number(c.sessions),
                memory(Some(c.peak_memory)),
                cpu(Some(c.cpu_time)),
            ]
        })
        .collect();
    println!(
        "{}",
        output::table(&["command", "sessions", "peak memory", "CPU time"], rows, 1)
    );
    println!(
        "{} of {} sessions have resource data. `~` marks an estimate, `n/a` no data (not zero).",
        output::number(r.sessions_with_data),
        output::number(r.sessions)
    );
    for note in &r.notes {
        println!("{note}");
    }
}

pub fn run(
    ctx: &Context,
    filters: &Filters,
    by: ResourcesBy,
    top: usize,
    display: output::Display,
) -> Result<()> {
    let by = match by {
        ResourcesBy::Session => "session",
        ResourcesBy::Project => "project",
        ResourcesBy::Branch => "branch",
        ResourcesBy::Issue => "issue",
    };
    let answer = api::resources(ctx, filters, by, top).map_err(|e| anyhow!(e))?;
    let r = &answer.data;
    let no_data = r.sessions_with_data == 0;
    match display.format {
        Format::Json => display.print_json(r)?,
        Format::Csv => {
            let rows: Vec<_> = r.rows.iter().collect();
            print!("{}", export::csv::resources(&rows)?);
        }
        Format::Table if no_data => println!("{NO_DATA}"),
        Format::Table => print_tables(r, by, top),
    }
    // Keeps the standard output of JSON and CSV readable for programs.
    if no_data && display.format != Format::Table {
        eprintln!("{NO_DATA}");
    }
    if answer.warnings > 0 {
        eprintln!(
            "{} warnings while reading the sessions and resource samples",
            answer.warnings
        );
    }
    for e in &answer.errors {
        eprintln!("error: {e}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use agentlens_core::analyzers::resources::PeakKind;

    use super::*;

    #[test]
    fn bytes_have_a_readable_unit() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1536), "1.5 KiB");
        assert_eq!(bytes(524_288_000), "500.0 MiB");
        assert_eq!(bytes(1_048_575), "1.0 MiB");
        assert_eq!(bytes(3 << 30), "3.0 GiB");
    }

    #[test]
    fn peaks_name_their_kind_and_mark_estimates() {
        let peak = |measured| {
            Some(PeakMemory {
                bytes: 2048,
                kind: PeakKind::Mixed,
                measured,
            })
        };
        assert_eq!(memory(peak(true)), "2.0 KiB (mixed)");
        assert_eq!(memory(peak(false)), "~2.0 KiB (mixed)");
        assert_eq!(memory(None), "n/a");
    }

    #[test]
    fn cpu_time_is_a_duration() {
        let time = |millis, measured| Some(CpuTime { millis, measured });
        assert_eq!(cpu(time(0, false)), "~0.0s");
        assert_eq!(cpu(time(4500, true)), "4.5s");
        assert_eq!(cpu(time(59_960, false)), "~1m00s");
        assert_eq!(cpu(time(185_000, false)), "~3m05s");
        assert_eq!(cpu(time(3_720_000, false)), "~1h02m");
        assert_eq!(cpu(None), "n/a");
    }
}
