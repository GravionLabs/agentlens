//! The AgentLens desktop application: a thin shell over `agentlens-core`.

pub mod api;

use std::fmt::Display;
use std::sync::{Arc, Mutex};

use api::{Answer, Context, Filters};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

type Shared<'a> = State<'a, Arc<Context>>;

/// Runs a blocking analysis off the UI thread.
async fn blocking<T, F>(ctx: &Shared<'_>, f: F) -> Result<Answer<T>, String>
where
    T: Serialize + Send + 'static,
    F: FnOnce(&Context) -> Result<Answer<T>, String> + Send + 'static,
{
    let ctx = Arc::clone(ctx);
    tauri::async_runtime::spawn_blocking(move || f(&ctx))
        .await
        .map_err(|e| format!("the analysis stopped unexpectedly: {e}"))?
}

#[tauri::command]
async fn refresh(ctx: Shared<'_>) -> Result<Answer<()>, String> {
    blocking(&ctx, api::refresh).await
}

#[tauri::command]
async fn overview(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<Vec<api::SourceOverview>>, String> {
    blocking(&ctx, move |c| api::overview(c, &filters)).await
}

#[tauri::command]
async fn advice(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::advice::AdviceReport>, String> {
    blocking(&ctx, move |c| api::advice(c, &filters)).await
}

/// The top changes to make, ready to apply (`limit` defaults to 5).
#[tauri::command]
async fn tips(
    ctx: Shared<'_>,
    filters: Filters,
    limit: Option<usize>,
) -> Result<Answer<agentlens_core::analyzers::tips::TipsReport>, String> {
    blocking(&ctx, move |c| api::tips(c, &filters, limit.unwrap_or(5))).await
}

#[tauri::command]
async fn skills(ctx: Shared<'_>, filters: Filters) -> Result<Answer<api::SkillsData>, String> {
    blocking(&ctx, move |c| api::skills(c, &filters)).await
}

/// The period against the window of the same length right before it (never a chosen window).
#[tauri::command]
async fn trend(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::trend::TrendReport>, String> {
    blocking(&ctx, move |c| api::trend(c, &filters, None)).await
}

#[tauri::command]
async fn context(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::context::ContextReport>, String> {
    blocking(&ctx, move |c| api::context(c, &filters)).await
}

#[tauri::command]
async fn unused(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::unused::UnusedReport>, String> {
    blocking(&ctx, move |c| api::unused(c, &filters)).await
}

#[tauri::command]
async fn flow(ctx: Shared<'_>, filters: Filters) -> Result<Answer<api::FlowData>, String> {
    blocking(&ctx, move |c| api::flow(c, &filters)).await
}

#[tauri::command]
async fn cost(
    ctx: Shared<'_>,
    filters: Filters,
    by: String,
    what_if: Option<String>,
    without: Option<Vec<String>>,
) -> Result<Answer<api::CostData>, String> {
    blocking(&ctx, move |c| {
        api::cost(
            c,
            &filters,
            &by,
            what_if.as_deref(),
            &without.unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command]
async fn efficiency(
    ctx: Shared<'_>,
    filters: Filters,
    by: String,
) -> Result<Answer<agentlens_core::analyzers::efficiency::EfficiencyReport>, String> {
    blocking(&ctx, move |c| api::efficiency(c, &filters, &by)).await
}

#[tauri::command]
async fn compare(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<agentlens_core::analyzers::compare::CompareReport>, String> {
    blocking(&ctx, move |c| api::compare(c, &filters)).await
}

#[tauri::command]
async fn sessions(
    ctx: Shared<'_>,
    filters: Filters,
) -> Result<Answer<Vec<agentlens_core::analyzers::timeline::SessionSummary>>, String> {
    blocking(&ctx, move |c| api::sessions(c, &filters)).await
}

#[tauri::command]
async fn timeline(
    ctx: Shared<'_>,
    filters: Filters,
    source: String,
    id: String,
) -> Result<Answer<agentlens_core::analyzers::timeline::Timeline>, String> {
    blocking(&ctx, move |c| api::timeline(c, &filters, &source, &id)).await
}

/// Exports a view to the file the user chose in the save dialog. Nothing is written without a path,
/// and only that one file.
#[tauri::command]
async fn export_view(
    ctx: Shared<'_>,
    view: String,
    format: String,
    filters: Filters,
    options: Option<api::ExportOptions>,
    path: String,
) -> Result<api::Exported, String> {
    let options = options.unwrap_or_default();
    let ctx = Arc::clone(&ctx);
    tauri::async_runtime::spawn_blocking(move || {
        api::export_to(&ctx, &view, &format, &filters, &options, path)
    })
    .await
    .map_err(|e| format!("the export stopped unexpectedly: {e}"))?
}

/// The suggested file name for the save dialog.
#[tauri::command]
fn export_name(view: String, format: String) -> String {
    api::export_file_name(&view, &format)
}

/// The version of the running application (injected into `tauri.conf.json` by the release build).
#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// The update found by the last check, waiting to be installed. Generic because a test cannot
/// build the updater's `Update`.
struct Pending<T>(Mutex<Option<T>>);

type PendingUpdate = Pending<Update>;

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Pending(Mutex::new(None))
    }
}

impl<T> Pending<T> {
    /// Replaces what the last check found; `None` when it found nothing.
    fn set(&self, update: Option<T>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = update;
    }

    /// The update to install. It is handed out once; installing again needs a new check.
    fn take(&self) -> Result<T, String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| "There is no update to install; check for updates first".into())
    }
}

/// A newer release than the running application.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    version: String,
    current_version: String,
    notes: Option<String>,
    date: Option<String>,
}

impl UpdateInfo {
    fn new(
        version: &str,
        current_version: &str,
        notes: Option<&str>,
        date: Option<impl Display>,
    ) -> Self {
        UpdateInfo {
            version: version.to_owned(),
            current_version: current_version.to_owned(),
            notes: notes.map(str::to_owned),
            date: date.map(|d| d.to_string()),
        }
    }
}

fn check_failed(error: impl Display) -> String {
    format!("Could not check for updates: {error}")
}

fn install_failed(error: impl Display) -> String {
    format!("Could not install the update: {error}")
}

/// Asks the release page whether a newer version exists. This is the only network
/// call of the application and it only happens when the user asks for it.
#[tauri::command]
async fn update_check(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateInfo>, String> {
    let update = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(check_failed)?;
    let info = update
        .as_ref()
        .map(|u| UpdateInfo::new(&u.version, &u.current_version, u.body.as_deref(), u.date));
    pending.set(update);
    Ok(info)
}

/// Downloads and installs the update found by the last check, then restarts.
#[tauri::command]
async fn update_install(app: AppHandle, pending: State<'_, PendingUpdate>) -> Result<(), String> {
    pending
        .take()?
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(install_failed)?;
    app.restart()
}

/// The directory that holds the running application's binaries (the CLI and the MCP server sit next to it).
fn bin_dir() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the application: {e}"))?;
    exe.parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| "cannot find the folder of the application".to_string())
}

/// The state of the command line tool links (on Windows: the user `PATH` entry); writes nothing.
#[tauri::command]
async fn cli_tools_status(ctx: Shared<'_>) -> Result<Answer<api::CliTools>, String> {
    let dir = bin_dir()?;
    blocking(&ctx, move |c| api::cli_tools_status(c, &dir)).await
}

/// Links (or copies) the CLI and the MCP server into `~/.local/bin`; on Windows adds their folder to the
/// user `PATH`.
#[tauri::command]
async fn cli_tools_install(ctx: Shared<'_>) -> Result<Answer<api::CliTools>, String> {
    let dir = bin_dir()?;
    blocking(&ctx, move |c| api::install_cli_tools(c, &dir)).await
}

/// Removes the links (or copies, or the user `PATH` entry on Windows) that `cli_tools_install` made.
#[tauri::command]
async fn cli_tools_remove(ctx: Shared<'_>) -> Result<Answer<api::CliTools>, String> {
    let dir = bin_dir()?;
    blocking(&ctx, move |c| api::remove_cli_tools(c, &dir)).await
}

/// Starts the application.
pub fn run() {
    let shared = Context::system().expect("cannot determine the home directory");
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(shared))
        .manage(PendingUpdate::default())
        .invoke_handler(tauri::generate_handler![
            app_version,
            export_view,
            export_name,
            refresh,
            overview,
            skills,
            advice,
            tips,
            context,
            unused,
            flow,
            cost,
            efficiency,
            trend,
            compare,
            sessions,
            timeline,
            update_check,
            update_install,
            cli_tools_status,
            cli_tools_install,
            cli_tools_remove
        ])
        .run(tauri::generate_context!())
        .expect("error while running AgentLens");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installing_without_a_pending_update_fails() {
        let pending = Pending::<&str>::default();
        assert_eq!(
            pending.take().unwrap_err(),
            "There is no update to install; check for updates first"
        );
    }

    #[test]
    fn a_pending_update_is_taken_only_once() {
        let pending = Pending::default();
        pending.set(Some("1.2.0"));
        assert_eq!(pending.take(), Ok("1.2.0"));
        assert!(pending.take().is_err());
    }

    #[test]
    fn a_check_that_finds_nothing_forgets_the_earlier_update() {
        let pending = Pending::default();
        pending.set(Some("1.2.0"));
        pending.set(None);
        assert!(pending.take().is_err());
    }

    #[test]
    fn the_answer_of_a_check_has_the_keys_the_frontend_reads() {
        let info = UpdateInfo::new("1.2.0", "1.1.0", Some("notes"), Some("2026-01-02"));
        assert_eq!(
            serde_json::to_value(info).unwrap(),
            serde_json::json!({
                "version": "1.2.0",
                "currentVersion": "1.1.0",
                "notes": "notes",
                "date": "2026-01-02",
            })
        );
        let bare = UpdateInfo::new("1.2.0", "1.1.0", None, None::<&str>);
        let bare = serde_json::to_value(bare).unwrap();
        assert!(bare["notes"].is_null() && bare["date"].is_null());
    }

    #[test]
    fn failures_say_which_step_failed() {
        assert_eq!(
            check_failed("offline"),
            "Could not check for updates: offline"
        );
        assert_eq!(
            install_failed("bad signature"),
            "Could not install the update: bad signature"
        );
    }
}
