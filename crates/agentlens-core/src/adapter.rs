//! The adapter interface: one implementation per session data source.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;

use jiff::Timestamp;

use crate::env::Env;
use crate::model::{Event, EventKind, Session, SessionEvents, Source};
use crate::worktree::WorktreeResolver;

/// A problem that prevents reading a whole session (as opposed to a
/// [`crate::model::Warning`], which only skips a record).
#[derive(Debug, thiserror::Error)]
pub enum AdapterError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{0}")]
    Other(String),
}

/// What an adapter found on this machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detection {
    pub found: bool,
    pub roots: Vec<PathBuf>,
    pub note: Option<String>,
}

impl Detection {
    pub fn not_found(note: impl Into<String>) -> Self {
        Detection {
            found: false,
            roots: Vec::new(),
            note: Some(note.into()),
        }
    }

    pub fn found(roots: Vec<PathBuf>) -> Self {
        Detection {
            found: true,
            roots,
            note: None,
        }
    }
}

/// The instants a selection covers: `[since, until)`, a missing bound is open (ADR 0014).
///
/// An analysis asks it whether an event counts and whether a session ends in the period; it never
/// compares a timestamp with the bounds itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Period {
    pub since: Option<Timestamp>,
    pub until: Option<Timestamp>,
}

impl Period {
    pub(crate) fn contains(&self, at: Timestamp) -> bool {
        self.since.is_none_or(|since| at >= since) && self.until.is_none_or(|until| at < until)
    }

    /// `true` if the session ends in the period: its end, or its start if it has no end. A session
    /// without any time ends in every period.
    pub fn ends_in(&self, session: &Session) -> bool {
        end_of(session).is_none_or(|end| self.contains(end))
    }

    /// `true` if the event counts: its own time lies in the period. An event without a time counts
    /// if its session ends in the period.
    pub fn counts(&self, session: &Session, event: &Event) -> bool {
        event
            .at
            .or_else(|| end_of(session))
            .is_none_or(|at| self.contains(at))
    }

    /// `true` if the session has an event that counts, or ends in the period: a recorded end can be
    /// later than the last event.
    pub fn selects(&self, se: &SessionEvents) -> bool {
        self.ends_in(&se.session) || se.events.iter().any(|e| self.counts(&se.session, e))
    }

    /// `true` if the session is part of a session count: it has an event that counts. Without a bound
    /// every session is, also one without events.
    pub fn has_counted(&self, se: &SessionEvents) -> bool {
        (self.since.is_none() && self.until.is_none())
            || se.events.iter().any(|e| self.counts(&se.session, e))
    }

    /// `true` if the event lies before `until`: it is counted or context. Nothing later is read.
    pub fn reads(&self, session: &Session, event: &Event) -> bool {
        let before_end = Period {
            since: None,
            until: self.until,
        };
        before_end.counts(session, event)
    }

    /// The sessions without their events at or after `until`, for an analysis whose figures depend on
    /// earlier and later events. Events before `since` stay: they are context, but do not count.
    pub fn up_to_end<'a>(&self, sessions: &'a [SessionEvents]) -> Cow<'a, [SessionEvents]> {
        if self.until.is_none() {
            return Cow::Borrowed(sessions);
        }
        let cut = |se: &SessionEvents| SessionEvents {
            session: se.session.clone(),
            events: se
                .events
                .iter()
                .filter(|e| self.reads(&se.session, e))
                .cloned()
                .collect(),
            warnings: se.warnings.clone(),
        };
        Cow::Owned(sessions.iter().map(cut).collect())
    }
}

/// The instant a session ends: its recorded end, or its start if it has none.
fn end_of(session: &Session) -> Option<Timestamp> {
    session.ended_at.or(session.started_at)
}

/// Restricts which sessions are read.
#[derive(Debug, Clone, Default)]
pub struct SessionFilter {
    /// The start of the period (inclusive).
    pub since: Option<Timestamp>,
    /// The end of the period (exclusive), so the period is `[since, until)`.
    pub until: Option<Timestamp>,
    /// Only sessions whose project directory is this directory or inside it.
    pub project: Option<PathBuf>,
    /// Only sessions with one of these ids. Unlike the other filters, a session
    /// without an id does not pass. Empty: no restriction.
    pub session: Vec<String>,
}

impl SessionFilter {
    pub fn period(&self) -> Period {
        Period {
            since: self.since,
            until: self.until,
        }
    }

    /// `true` if the session passes the filter. Sessions without the needed
    /// metadata pass, so that missing data does not hide them.
    ///
    /// A session counts at its end (its start if it has no end): it passes when
    /// that instant is at or after `since` and before `until`.
    pub fn matches(&self, session: &Session) -> bool {
        self.matches_id_and_project(session) && self.period().ends_in(session)
    }

    /// Like [`SessionFilter::matches`], but the period selects events: a session passes when it has an
    /// event in the period or ends in it ([`Period::selects`]). It passes whole; the analysis asks
    /// [`Period::counts`] for each event.
    pub fn matches_events(&self, se: &SessionEvents) -> bool {
        self.matches_id_and_project(&se.session) && self.period().selects(se)
    }

    pub(crate) fn matches_id_and_project(&self, session: &Session) -> bool {
        if !self.session.is_empty() && !self.session.contains(&session.id) {
            return false;
        }
        if let (Some(project), Some(dir)) = (&self.project, &session.project_dir)
            && !dir.starts_with(project)
        {
            return false;
        }
        true
    }
}

/// How the period of a filter selects sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Selection {
    /// [`SessionFilter::matches`]
    SessionEnd,
    /// [`SessionFilter::matches_events`]
    Events,
}

impl Selection {
    fn matches(self, filter: &SessionFilter, se: &SessionEvents) -> bool {
        match self {
            Selection::SessionEnd => filter.matches(&se.session),
            Selection::Events => filter.matches_events(se),
        }
    }
}

pub type SessionIter<'a> = Box<dyn Iterator<Item = Result<SessionEvents, AdapterError>> + 'a>;

/// Reads the sessions of one source and translates them into normalized events.
pub trait Adapter: Send + Sync {
    fn id(&self) -> Source;

    /// `true` for adapters that read an export of sessions other adapters read
    /// locally (OpenTelemetry). The registry merges such a session into its
    /// local copy instead of counting it twice, see [`merge_export`].
    fn is_export(&self) -> bool {
        false
    }

    /// The sources of the sessions this adapter yields (`--source` selects by
    /// these). Differs from `id` for imports whose sessions belong to a client.
    fn sources(&self) -> Vec<Source> {
        vec![self.id()]
    }

    /// Cheap check whether data for this source exists; must not read sessions.
    fn detect(&self, env: &Env) -> Detection;

    /// Reads sessions lazily. Adapters should skip data the filter obviously
    /// excludes (e.g. by file modification time); the registry additionally
    /// applies [`SessionFilter::matches`] or [`SessionFilter::matches_events`].
    /// A yielded session is complete: events outside the period stay in it.
    fn sessions<'a>(&'a self, env: &'a Env, filter: &'a SessionFilter) -> SessionIter<'a>;
}

/// Clients stamp a request a few milliseconds apart from the span or log record
/// of the same request (Copilot CLI: 2 to 4 ms). Local usage this close outside
/// the exported range still belongs to it.
const MERGE_TOLERANCE_MS: i64 = 250;

/// Merges an export (OpenTelemetry) of a session into its local copy.
///
/// The export's usage events carry what the client measured itself (cost, skill
/// attribution) and replace the local usage events inside the time range the
/// export covers; local usage outside that range stays, so a partial export
/// does not undercount. Everything else comes from the local copy, which also
/// supplies project, branch and model where the export has none.
pub fn merge_export(local: SessionEvents, export: SessionEvents) -> SessionEvents {
    let usage_times: Vec<Timestamp> = export
        .events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::Usage(_)))
        .filter_map(|e| e.at)
        .collect();
    let (Some(&from), Some(&to)) = (usage_times.iter().min(), usage_times.iter().max()) else {
        // The export holds no timed usage: nothing to replace.
        return local;
    };
    let slack = jiff::SignedDuration::from_millis(MERGE_TOLERANCE_MS);
    let (from, to) = (
        from.checked_sub(slack).unwrap_or(from),
        to.checked_add(slack).unwrap_or(to),
    );
    let in_range = |e: &Event| e.at.is_some_and(|t| t >= from && t <= to);
    let mut merged = local;
    merged
        .events
        .retain(|e| !(matches!(e.kind, EventKind::Usage(_)) && in_range(e)));
    merged.events.extend(
        export
            .events
            .into_iter()
            .filter(|e| matches!(e.kind, EventKind::Usage(_)) && in_range(e)),
    );
    // Order by time; an event without a time stays behind the event before it.
    let mut last = None;
    let mut keyed: Vec<(Option<Timestamp>, Event)> = merged
        .events
        .into_iter()
        .map(|e| {
            last = e.at.or(last);
            (last, e)
        })
        .collect();
    keyed.sort_by_key(|(k, _)| *k);
    merged.events = keyed.into_iter().map(|(_, e)| e).collect();
    merged.warnings.extend(export.warnings);
    if merged.session.model.is_none() {
        merged.session.model = export.session.model;
    }
    merged.session.started_at = merged.session.started_at.or(export.session.started_at);
    merged.session.ended_at = merged.session.ended_at.max(export.session.ended_at);
    merged
}

/// Sessions read for one selection, kept for a while by a caching registry.
type CacheKey = (
    Selection,
    Option<Timestamp>,
    Option<Timestamp>,
    Option<PathBuf>,
    Vec<String>,
    Vec<Source>,
);
type Cached = (
    std::time::Instant,
    std::sync::Arc<Vec<Result<SessionEvents, String>>>,
);

/// All adapters known to the program.
#[derive(Default)]
pub struct Registry {
    adapters: Vec<Box<dyn Adapter>>,
    cache: Option<RegistryCache>,
}

struct RegistryCache {
    ttl: std::time::Duration,
    entries: std::sync::Mutex<HashMap<CacheKey, Cached>>,
}

impl Registry {
    pub fn new() -> Self {
        Registry::default()
    }

    /// Keeps the sessions of a selection for `ttl`, so that several analyses of
    /// the same selection read the client files once (the desktop application
    /// asks for one analysis per view). [`Registry::clear_cache`] forgets them.
    pub fn with_cache(mut self, ttl: std::time::Duration) -> Registry {
        self.cache = Some(RegistryCache {
            ttl,
            entries: std::sync::Mutex::new(HashMap::new()),
        });
        self
    }

    /// Forgets cached sessions, so the next analysis reads the files again.
    pub fn clear_cache(&self) {
        if let Some(c) = &self.cache {
            c.entries.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    pub fn register(&mut self, adapter: Box<dyn Adapter>) {
        self.adapters.push(adapter);
    }

    pub fn adapters(&self) -> impl Iterator<Item = &dyn Adapter> {
        self.adapters.iter().map(|a| a.as_ref())
    }

    pub fn get(&self, source: Source) -> Option<&dyn Adapter> {
        self.adapters().find(|a| a.id() == source)
    }

    pub fn detect_all(&self, env: &Env) -> Vec<(Source, Detection)> {
        self.adapters().map(|a| (a.id(), a.detect(env))).collect()
    }

    /// Sessions of all adapters whose source is in `only` (all if empty) that
    /// pass `filter` ([`SessionFilter::matches`]). Adapters that were not detected are skipped.
    pub fn sessions<'a>(
        &'a self,
        env: &'a Env,
        filter: &'a SessionFilter,
        only: &'a [Source],
    ) -> SessionIter<'a> {
        self.select(env, filter, only, Selection::SessionEnd)
    }

    /// Like [`Registry::sessions`], but the period selects events: every session with an event in the
    /// period, or that ends in it ([`SessionFilter::matches_events`]).
    pub fn sessions_with_events<'a>(
        &'a self,
        env: &'a Env,
        filter: &'a SessionFilter,
        only: &'a [Source],
    ) -> SessionIter<'a> {
        self.select(env, filter, only, Selection::Events)
    }

    fn select<'a>(
        &'a self,
        env: &'a Env,
        filter: &'a SessionFilter,
        only: &'a [Source],
        selection: Selection,
    ) -> SessionIter<'a> {
        let Some(cache) = &self.cache else {
            return self.read_sessions(env, filter, only, selection);
        };
        let mut sources = only.to_vec();
        sources.sort();
        let key: CacheKey = (
            selection,
            filter.since,
            filter.until,
            filter.project.clone(),
            filter.session.clone(),
            sources,
        );
        let fresh = {
            let entries = cache.entries.lock().unwrap_or_else(|e| e.into_inner());
            entries
                .get(&key)
                .filter(|(at, _)| at.elapsed() < cache.ttl)
                .map(|(_, v)| std::sync::Arc::clone(v))
        };
        let all = fresh.unwrap_or_else(|| {
            let read: Vec<Result<SessionEvents, String>> = self
                .read_sessions(env, filter, only, selection)
                .map(|r| r.map_err(|e| e.to_string()))
                .collect();
            let read = std::sync::Arc::new(read);
            cache
                .entries
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(
                    key,
                    (std::time::Instant::now(), std::sync::Arc::clone(&read)),
                );
            read
        });
        Box::new((0..all.len()).map(move |i| all[i].clone().map_err(AdapterError::Other)))
    }

    fn read_sessions<'a>(
        &'a self,
        env: &'a Env,
        filter: &'a SessionFilter,
        only: &'a [Source],
        selection: Selection,
    ) -> SessionIter<'a> {
        let selected: Vec<&dyn Adapter> = self
            .adapters()
            .filter(|a| only.is_empty() || a.sources().iter().any(|s| only.contains(s)))
            .filter(|a| a.detect(env).found)
            .collect();
        let (exports, locals): (Vec<&dyn Adapter>, Vec<&dyn Adapter>) =
            selected.into_iter().partition(|a| a.is_export());
        let matches = move |r: &Result<SessionEvents, AdapterError>| {
            r.as_ref()
                .map(|s| selection.matches(filter, s))
                .unwrap_or(true)
        };
        // A worktree resolves to its repository here, once for every adapter,
        // before the project filter looks at the directory.
        let mut resolver = WorktreeResolver::new();
        let resolve = move |mut r: Result<SessionEvents, AdapterError>| {
            if let Ok(s) = &mut r {
                resolver.apply(&mut s.session);
            }
            r
        };
        let local = locals
            .into_iter()
            .flat_map(move |a| a.sessions(env, filter));
        if exports.is_empty() {
            return Box::new(local.map(resolve).filter(matches));
        }

        // Exports are read first: a session that is also local is merged, one
        // that is not stays as it is.
        let mut exported: HashMap<(Source, String), SessionEvents> = HashMap::new();
        let mut errors = Vec::new();
        for r in exports.into_iter().flat_map(|a| a.sessions(env, filter)) {
            match r {
                Ok(s) => {
                    exported.insert((s.session.source, s.session.id.clone()), s);
                }
                Err(e) => errors.push(Err(e)),
            }
        }
        let mut local = local;
        let mut leftovers: Option<Vec<SessionEvents>> = None;
        let merged = std::iter::from_fn(move || match local.next() {
            Some(Ok(s)) => {
                let key = (s.session.source, s.session.id.clone());
                Some(Ok(match exported.remove(&key) {
                    Some(export) => merge_export(s, export),
                    None => s,
                }))
            }
            Some(err) => Some(err),
            // Local sessions are done: emit the exports without a local copy.
            None => leftovers
                .get_or_insert_with(|| {
                    let mut v: Vec<SessionEvents> = exported.drain().map(|(_, s)| s).collect();
                    v.sort_by(|a, b| b.session.id.cmp(&a.session.id));
                    v
                })
                .pop()
                .map(Ok),
        });
        Box::new(
            errors
                .into_iter()
                .chain(merged)
                .map(resolve)
                .filter(matches),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dummy {
        source: Source,
        found: bool,
        sessions: Vec<Session>,
    }

    impl Adapter for Dummy {
        fn id(&self) -> Source {
            self.source
        }

        fn detect(&self, _env: &Env) -> Detection {
            if self.found {
                Detection::found(vec!["/dummy".into()])
            } else {
                Detection::not_found("absent")
            }
        }

        fn sessions<'a>(&'a self, _env: &'a Env, _filter: &'a SessionFilter) -> SessionIter<'a> {
            Box::new(
                self.sessions
                    .iter()
                    .cloned()
                    .map(|s| Ok(SessionEvents::new(s))),
            )
        }
    }

    fn registry() -> Registry {
        let mut old = Session::new("old", Source::ClaudeCode);
        old.ended_at = Some("2026-01-01T00:00:00Z".parse().unwrap());
        let mut new = Session::new("new", Source::ClaudeCode);
        new.ended_at = Some("2026-10-01T00:00:00Z".parse().unwrap());
        new.project_dir = Some("/work/a/sub".into());
        let mut r = Registry::new();
        r.register(Box::new(Dummy {
            source: Source::ClaudeCode,
            found: true,
            sessions: vec![old, new],
        }));
        r.register(Box::new(Dummy {
            source: Source::OpenCode,
            found: false,
            sessions: vec![Session::new("x", Source::OpenCode)],
        }));
        r
    }

    fn ids(r: &Registry, filter: &SessionFilter, only: &[Source]) -> Vec<String> {
        let env = Env::for_home("/h");
        r.sessions(&env, filter, only)
            .map(|s| s.unwrap().session.id)
            .collect()
    }

    #[test]
    fn sessions_of_a_worktree_belong_to_the_main_repository() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let wt = repo.join(".worktrees/feat");
        let admin = repo.join(".git/worktrees/feat");
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::write(admin.join("commondir"), "../..\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", admin.display())).unwrap();
        let mut main = Session::new("main", Source::ClaudeCode);
        main.project_dir = Some(repo.clone());
        let mut linked = Session::new("linked", Source::ClaudeCode);
        linked.project_dir = Some(wt.clone());
        let mut r = Registry::new();
        r.register(Box::new(Dummy {
            source: Source::ClaudeCode,
            found: true,
            sessions: vec![main, linked],
        }));
        let env = Env::for_home("/h");
        let filter = SessionFilter {
            project: Some(repo.clone()),
            ..SessionFilter::default()
        };
        let found: Vec<Session> = r
            .sessions(&env, &filter, &[])
            .map(|s| s.unwrap().session)
            .collect();
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .all(|s| s.project_dir.as_deref() == Some(repo.as_path()))
        );
        assert_eq!(found[0].worktree_dir, None);
        assert_eq!(found[1].worktree_dir.as_deref(), Some(wt.as_path()));
    }

    #[test]
    fn session_filter_keeps_only_listed_ids() {
        let f = SessionFilter {
            session: vec!["a".into(), "c".into()],
            ..SessionFilter::default()
        };
        assert!(f.matches(&Session::new("a", Source::ClaudeCode)));
        assert!(!f.matches(&Session::new("b", Source::ClaudeCode)));
        assert!(!f.matches(&Session::new("", Source::ClaudeCode)));
        assert!(SessionFilter::default().matches(&Session::new("", Source::ClaudeCode)));
    }

    #[test]
    fn adapter_is_discovered_through_the_registry() {
        let r = registry();
        let env = Env::for_home("/h");
        let det = r.detect_all(&env);
        assert_eq!(det.len(), 2);
        assert!(det[0].1.found && !det[1].1.found);
        assert!(r.get(Source::ClaudeCode).is_some());
        assert!(r.get(Source::CopilotCli).is_none());
    }

    #[test]
    fn undetected_adapters_are_skipped() {
        assert_eq!(
            ids(&registry(), &SessionFilter::default(), &[]),
            ["old", "new"]
        );
    }

    #[test]
    fn since_filter_drops_old_sessions() {
        let f = SessionFilter {
            since: Some("2026-06-01T00:00:00Z".parse().unwrap()),
            ..SessionFilter::default()
        };
        assert_eq!(ids(&registry(), &f, &[]), ["new"]);
    }

    #[test]
    fn until_filter_drops_new_sessions() {
        let f = SessionFilter {
            until: Some("2026-06-01T00:00:00Z".parse().unwrap()),
            ..SessionFilter::default()
        };
        assert_eq!(ids(&registry(), &f, &[]), ["old"]);
    }

    fn at(ts: &str) -> Option<Timestamp> {
        Some(ts.parse().unwrap())
    }

    fn timed(started: Option<Timestamp>, ended: Option<Timestamp>) -> Session {
        let mut s = Session::new("s", Source::ClaudeCode);
        s.started_at = started;
        s.ended_at = ended;
        s
    }

    fn window() -> SessionFilter {
        SessionFilter {
            since: at("2026-10-01T00:00:00Z"),
            until: at("2026-10-08T00:00:00Z"),
            ..SessionFilter::default()
        }
    }

    #[test]
    fn since_is_inclusive_and_until_is_exclusive() {
        let f = window();
        assert!(f.matches(&timed(None, at("2026-10-01T00:00:00Z"))));
        assert!(f.matches(&timed(None, at("2026-10-07T23:59:59Z"))));
        assert!(!f.matches(&timed(None, at("2026-10-08T00:00:00Z"))));
        assert!(!f.matches(&timed(None, at("2026-09-30T23:59:59Z"))));
    }

    #[test]
    fn a_session_counts_at_its_end_or_at_its_start_without_one() {
        let f = window();
        // Started before the window, ended inside it: kept.
        assert!(f.matches(&timed(
            at("2026-09-20T00:00:00Z"),
            at("2026-10-02T00:00:00Z")
        )));
        // Started inside the window, ended after it: dropped.
        assert!(!f.matches(&timed(
            at("2026-10-07T00:00:00Z"),
            at("2026-10-09T00:00:00Z")
        )));
        // No end: the start decides.
        assert!(f.matches(&timed(at("2026-10-03T00:00:00Z"), None)));
        assert!(!f.matches(&timed(at("2026-10-08T00:00:00Z"), None)));
    }

    #[test]
    fn a_session_without_times_passes_both_bounds() {
        assert!(window().matches(&timed(None, None)));
    }

    #[test]
    fn project_filter_keeps_sessions_without_project_metadata() {
        let f = SessionFilter {
            project: Some("/work/a".into()),
            ..SessionFilter::default()
        };
        assert_eq!(ids(&registry(), &f, &[]), ["old", "new"]);
        let f = SessionFilter {
            project: Some("/work/b".into()),
            ..SessionFilter::default()
        };
        assert_eq!(ids(&registry(), &f, &[]), ["old"]);
    }

    #[test]
    fn source_selection_restricts_adapters() {
        assert!(ids(&registry(), &SessionFilter::default(), &[Source::OpenCode]).is_empty());
    }

    fn usage_at(at: &str, input: u64, skill: Option<&str>) -> (Option<Timestamp>, EventKind) {
        (
            Some(at.parse().unwrap()),
            EventKind::Usage(crate::model::Usage {
                input,
                skill: skill.map(Into::into),
                ..crate::model::Usage::default()
            }),
        )
    }

    fn session_with(events: Vec<(Option<Timestamp>, EventKind)>) -> SessionEvents {
        let mut se = SessionEvents::new(Session::new("s", Source::ClaudeCode));
        for (at, k) in events {
            se.push(at, k);
        }
        se
    }

    fn inputs(se: &SessionEvents) -> Vec<(u64, Option<String>)> {
        se.events
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Usage(u) => Some((u.input, u.skill.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn export_usage_replaces_local_usage_inside_its_range_only() {
        let local = session_with(vec![
            usage_at("2026-10-01T10:00:00Z", 1, None),
            usage_at("2026-10-01T10:01:00Z", 2, None),
            (
                Some("2026-10-01T10:01:30Z".parse().unwrap()),
                EventKind::Compaction,
            ),
            usage_at("2026-10-01T10:02:00Z", 3, None),
            usage_at("2026-10-01T10:05:00Z", 4, None),
        ]);
        let export = session_with(vec![
            usage_at("2026-10-01T10:01:00Z", 20, Some("demo")),
            usage_at("2026-10-01T10:02:00Z", 30, Some("demo")),
        ]);
        let merged = merge_export(local, export);
        assert_eq!(
            inputs(&merged),
            [
                (1, None),
                (20, Some("demo".into())),
                (30, Some("demo".into())),
                (4, None)
            ]
        );
        // Non-usage events come from the local copy and stay in time order.
        let kinds: Vec<_> = merged
            .events
            .iter()
            .map(|e| matches!(e.kind, EventKind::Compaction))
            .collect();
        assert_eq!(kinds, [false, false, true, false, false]);
    }

    #[test]
    fn an_export_without_usage_leaves_the_local_copy_alone_and_fills_metadata() {
        let mut local = session_with(vec![usage_at("2026-10-01T10:00:00Z", 1, None)]);
        local.session.project_dir = Some("/work/demo".into());
        let mut export = session_with(vec![(
            Some("2026-10-01T10:00:00Z".parse().unwrap()),
            EventKind::UserTurn,
        )]);
        export.session.model = Some("m".into());
        let merged = merge_export(local.clone(), export);
        assert_eq!(merged.events, local.events);
        let mut export = session_with(vec![usage_at("2026-10-01T10:00:00Z", 9, None)]);
        export.session.model = Some("m".into());
        let merged = merge_export(local, export);
        assert_eq!(merged.session.model.as_deref(), Some("m"));
        assert_eq!(
            merged.session.project_dir.as_deref(),
            Some(std::path::Path::new("/work/demo"))
        );
    }

    #[test]
    fn events_without_a_time_keep_their_place() {
        let local = session_with(vec![
            usage_at("2026-10-01T10:00:00Z", 1, None),
            (None, EventKind::UserTurn),
            usage_at("2026-10-01T10:05:00Z", 2, None),
        ]);
        let export = session_with(vec![usage_at("2026-10-01T10:03:00Z", 7, None)]);
        let merged = merge_export(local, export);
        let order: Vec<_> = merged
            .events
            .iter()
            .map(|e| match &e.kind {
                EventKind::Usage(u) => u.input as i64,
                _ => -1,
            })
            .collect();
        assert_eq!(order, [1, -1, 7, 2]);
    }

    struct Counting(std::sync::Arc<std::sync::atomic::AtomicU32>);

    impl Adapter for Counting {
        fn id(&self) -> Source {
            Source::ClaudeCode
        }

        fn detect(&self, _env: &Env) -> Detection {
            Detection::found(vec!["/x".into()])
        }

        fn sessions<'a>(&'a self, _env: &'a Env, _filter: &'a SessionFilter) -> SessionIter<'a> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::new(std::iter::once(Ok(SessionEvents::new(Session::new(
                "a",
                Source::ClaudeCode,
            )))))
        }
    }

    #[test]
    fn a_caching_registry_reads_a_selection_once_until_it_is_cleared() {
        use std::sync::atomic::Ordering::SeqCst;
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut r = Registry::new().with_cache(std::time::Duration::from_secs(60));
        r.register(Box::new(Counting(calls.clone())));
        let env = Env::for_home("/h");
        let all = SessionFilter::default();
        let ids = |f: &SessionFilter| -> Vec<String> {
            r.sessions(&env, f, &[])
                .map(|s| s.unwrap().session.id)
                .collect()
        };
        assert_eq!(ids(&all), ["a"]);
        assert_eq!(ids(&all), ["a"]);
        assert_eq!(calls.load(SeqCst), 1);
        // Another selection is read on its own.
        let recent = SessionFilter {
            since: Some("2026-01-01T00:00:00Z".parse().unwrap()),
            ..SessionFilter::default()
        };
        ids(&recent);
        assert_eq!(calls.load(SeqCst), 2);
        r.clear_cache();
        ids(&all);
        assert_eq!(calls.load(SeqCst), 3);
        // Without a cache every call reads.
        let mut plain = Registry::new();
        plain.register(Box::new(Counting(calls.clone())));
        plain.sessions(&env, &all, &[]).count();
        plain.sessions(&env, &all, &[]).count();
        assert_eq!(calls.load(SeqCst), 5);
    }

    #[test]
    fn selections_that_differ_only_by_until_are_cached_apart() {
        use std::sync::atomic::Ordering::SeqCst;
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut r = Registry::new().with_cache(std::time::Duration::from_secs(60));
        r.register(Box::new(Counting(calls.clone())));
        let env = Env::for_home("/h");
        let since = Some("2026-01-01T00:00:00Z".parse().unwrap());
        let open = SessionFilter {
            since,
            ..SessionFilter::default()
        };
        let closed = SessionFilter {
            since,
            until: Some("2026-02-01T00:00:00Z".parse().unwrap()),
            ..SessionFilter::default()
        };
        r.sessions(&env, &open, &[]).count();
        r.sessions(&env, &closed, &[]).count();
        assert_eq!(calls.load(SeqCst), 2);
        r.sessions(&env, &closed, &[]).count();
        assert_eq!(calls.load(SeqCst), 2);
    }

    #[test]
    fn an_expired_entry_is_read_again() {
        use std::sync::atomic::Ordering::SeqCst;
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let mut r = Registry::new().with_cache(std::time::Duration::ZERO);
        r.register(Box::new(Counting(calls.clone())));
        let env = Env::for_home("/h");
        r.sessions(&env, &SessionFilter::default(), &[]).count();
        r.sessions(&env, &SessionFilter::default(), &[]).count();
        assert_eq!(calls.load(SeqCst), 2);
    }

    /// The session `id` from `started` to `ended` with a request at each of `requests`.
    fn requests_at(id: &str, started: &str, ended: &str, requests: &[&str]) -> SessionEvents {
        let mut se = SessionEvents::new(timed(at(started), at(ended)));
        se.session.id = id.into();
        for t in requests {
            se.push(at(t), EventKind::Usage(crate::model::Usage::default()));
        }
        se
    }

    /// Yields whole sessions with their events, as a client or as an export of one.
    struct Events {
        export: bool,
        sessions: Vec<SessionEvents>,
    }

    impl Adapter for Events {
        fn id(&self) -> Source {
            Source::ClaudeCode
        }

        fn is_export(&self) -> bool {
            self.export
        }

        fn detect(&self, _env: &Env) -> Detection {
            Detection::found(vec!["/x".into()])
        }

        fn sessions<'a>(&'a self, _env: &'a Env, _filter: &'a SessionFilter) -> SessionIter<'a> {
            Box::new(self.sessions.iter().cloned().map(Ok))
        }
    }

    #[test]
    fn an_event_counts_by_its_own_time_from_since_until_before_until() {
        let period = window().period();
        let session = timed(None, at("2026-12-01T00:00:00Z"));
        let counts = |t: &str| period.counts(&session, &Event::new(at(t), EventKind::UserTurn));
        assert!(!counts("2026-09-30T23:59:59Z"));
        assert!(counts("2026-10-01T00:00:00Z"));
        assert!(counts("2026-10-07T23:59:59Z"));
        assert!(!counts("2026-10-08T00:00:00Z"));
    }

    #[test]
    fn an_event_without_a_time_counts_when_its_session_ends_in_the_period() {
        let period = window().period();
        let event = Event::new(None, EventKind::UserTurn);
        assert!(period.counts(&timed(None, at("2026-10-02T00:00:00Z")), &event));
        assert!(!period.counts(&timed(None, at("2026-10-09T00:00:00Z")), &event));
        assert!(period.counts(&timed(None, None), &event), "no time at all");
    }

    #[test]
    fn up_to_end_drops_what_happened_at_or_after_until_and_keeps_the_context_before_since() {
        let se = requests_at(
            "a",
            "2026-09-01T00:00:00Z",
            "2026-10-09T00:00:00Z",
            &[
                "2026-09-01T00:00:00Z",
                "2026-10-02T00:00:00Z",
                "2026-10-08T00:00:00Z",
            ],
        );
        let sessions = [se];
        let cut = window().period().up_to_end(&sessions);
        let times: Vec<_> = cut[0].events.iter().map(|e| e.at).collect();
        assert_eq!(
            times,
            [at("2026-09-01T00:00:00Z"), at("2026-10-02T00:00:00Z")]
        );
        assert_eq!(cut[0].session, sessions[0].session);
    }

    #[test]
    fn sessions_with_events_reads_every_session_active_in_the_period_as_a_whole() {
        let mut r = Registry::new().with_cache(std::time::Duration::from_secs(60));
        r.register(Box::new(Events {
            export: false,
            sessions: vec![
                requests_at(
                    "goes-on",
                    "2026-10-02T00:00:00Z",
                    "2026-10-09T00:00:00Z",
                    &["2026-10-02T00:00:00Z", "2026-10-09T00:00:00Z"],
                ),
                requests_at(
                    "around",
                    "2026-09-01T00:00:00Z",
                    "2026-10-09T00:00:00Z",
                    &["2026-09-01T00:00:00Z", "2026-10-09T00:00:00Z"],
                ),
                requests_at(
                    "only-ends",
                    "2026-09-01T00:00:00Z",
                    "2026-10-03T00:00:00Z",
                    &["2026-09-01T00:00:00Z"],
                ),
                requests_at(
                    "before",
                    "2026-09-01T00:00:00Z",
                    "2026-09-02T00:00:00Z",
                    &["2026-09-01T00:00:00Z"],
                ),
            ],
        }));
        let env = Env::for_home("/h");
        let filter = window();
        let read = || -> Vec<(String, usize)> {
            r.sessions_with_events(&env, &filter, &[])
                .map(|s| s.unwrap())
                .map(|s| (s.session.id, s.events.len()))
                .collect()
        };
        let active = [("goes-on".to_owned(), 2), ("only-ends".to_owned(), 1)];
        // The same filter under both rules, in both orders: the cache keeps them apart.
        assert_eq!(read(), active);
        assert_eq!(ids(&r, &filter, &[]), ["only-ends"]);
        assert_eq!(read(), active);
        let named = SessionFilter {
            session: vec!["only-ends".into()],
            ..window()
        };
        assert_eq!(r.sessions_with_events(&env, &named, &[]).count(), 1);
    }

    #[test]
    fn an_export_is_merged_into_the_whole_session_before_the_period_selects() {
        let day = |d: u32| format!("2026-10-{d:02}T00:00:00Z");
        let (first, second, last) = (day(2), day(3), day(9));
        // The local copy ends before the period; only the export knows the later requests.
        let local = requests_at("s", &first, &first, &[&first]);
        let export = requests_at("s", &second, &last, &[&second, &last]);
        let mut r = Registry::new();
        for (is_export, se) in [(false, local), (true, export)] {
            r.register(Box::new(Events {
                export: is_export,
                sessions: vec![se],
            }));
        }
        let filter = SessionFilter {
            since: at(&last),
            ..SessionFilter::default()
        };
        let env = Env::for_home("/h");
        let read: Vec<_> = r
            .sessions_with_events(&env, &filter, &[])
            .map(|s| s.unwrap())
            .collect();
        assert_eq!(read.len(), 1);
        let times: Vec<_> = read[0].events.iter().map(|e| e.at).collect();
        assert_eq!(times, [at(&first), at(&second), at(&last)]);
    }
}
