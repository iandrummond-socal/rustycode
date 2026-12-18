//! The Buddy's reducer (DESIGN CONTRACTS, "Reducer rules", in the plan): a full snapshot from the page plus a
//! clock in, one `Presentation` out. Pure: time is always passed in and nothing here reads the clock, so every
//! rule is testable without AppKit or a page.

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use serde::Deserialize;

/// How long the hop lasts. The celebrate clip's frames add up to the same 900 ms; a test in `clips.rs` ties
/// the two.
pub const CELEBRATE_MS: u64 = 900;
pub const CELEBRATE: Duration = Duration::from_millis(CELEBRATE_MS);

/// The label shown whenever the reducer has no trustworthy state.
pub const NOT_CONNECTED: &str = "RustyCode is not connected";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Idle,
    Work,
    Wait,
    Error,
    Celebrate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    None,
    Question,
    Approval,
    Error,
}

/// What the panel draws. `target` is a feed token, never a session id; `label` never holds a title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub pose: Pose,
    pub badge: Badge,
    pub attention: usize,
    pub running: usize,
    pub target: Option<String>,
    pub label: String,
}

/// The page's view of one root session. `idle` also stands for upstream's `failed`, `done` and `ready`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionState {
    Approval,
    Input,
    Working,
    Idle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Succeeded,
    Failed,
    Interrupted,
}

/// The latest terminal event the feed saw live for a session; `seq` counts across the whole feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Finish {
    pub seq: u64,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct BuddySession {
    /// Random, minted by the feed. Never `InboxEntry.key`, so Rust never learns a session id or server URL.
    pub token: String,
    pub state: SessionState,
    /// Epoch milliseconds, or null when unknown.
    pub since: Option<i64>,
    pub finish: Option<Finish>,
}

/// One full snapshot from the page. A new `feed` resets the reducer; a `rev` that does not rise is ignored.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct BuddySnapshot {
    pub feed: String,
    pub rev: u64,
    pub ready: bool,
    pub sessions: Vec<BuddySession>,
}

impl BuddySession {
    fn waiting(&self) -> bool {
        matches!(self.state, SessionState::Approval | SessionState::Input)
    }

    fn working(&self) -> bool {
        self.state == SessionState::Working
    }

    /// A failure counts only while the session is idle: the feed drops the finish when the user opens the
    /// session, retries it or removes it, and that is the acknowledgement.
    fn failed(&self) -> bool {
        self.state == SessionState::Idle && matches!(self.finish, Some(Finish { outcome: Outcome::Failed, .. }))
    }
}

/// Oldest first: smallest `since`, with an unknown `since` after every known one, then smallest token so the
/// order never depends on the page's row order.
fn oldest_first(a: &BuddySession, b: &BuddySession) -> Ordering {
    match (a.since, b.since) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
    .then_with(|| a.token.cmp(&b.token))
}

fn oldest<'a>(sessions: impl Iterator<Item = &'a BuddySession>) -> Option<&'a BuddySession> {
    sessions.min_by(|a, b| oldest_first(a, b))
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The reducer's memory between snapshots. Everything the panel draws comes from `present`.
#[derive(Debug)]
pub struct Reducer {
    /// The feed whose snapshots are accepted; a different one resets everything.
    feed: Option<String>,
    /// The last accepted `rev` of that feed.
    rev: Option<u64>,
    /// The current snapshot's sessions, or `None` while not connected (no snapshot yet, or `ready: false`).
    sessions: Option<Vec<BuddySession>>,
    /// The next ready snapshot only records the highest `seq`: finishes that happened before the Buddy was
    /// looking must never hop.
    baseline: bool,
    /// The highest finish `seq` seen in this feed. A `seq` at or below it never hops again.
    max_seq: Option<u64>,
    /// The session that is hopping and when the hop ends.
    celebrate: Option<(String, Instant)>,
}

impl Default for Reducer {
    fn default() -> Self {
        Self::new()
    }
}

impl Reducer {
    pub fn new() -> Self {
        Self { feed: None, rev: None, sessions: None, baseline: true, max_seq: None, celebrate: None }
    }

    /// Forget everything, as after a page load. The next snapshot is accepted whatever its feed and `rev`,
    /// and is a baseline.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// The feed whose snapshots are being accepted, so a click can tell the page which feed its token is from.
    pub fn feed(&self) -> Option<&str> {
        self.feed.as_deref()
    }

    /// Take one snapshot. Returns false when it was ignored because its `rev` did not rise within its feed.
    pub fn apply(&mut self, snapshot: BuddySnapshot, now: Instant) -> bool {
        if self.feed.as_deref() != Some(snapshot.feed.as_str()) {
            // A new feed means a new page or a restarted feed: its counters start again, so nothing from the
            // old one can be compared with it.
            self.reset();
            self.feed = Some(snapshot.feed.clone());
        } else if self.rev.is_some_and(|rev| snapshot.rev <= rev) {
            return false;
        }
        self.rev = Some(snapshot.rev);

        if !snapshot.ready {
            // Not connected: show nothing stale. The feed and the highest `seq` stay, because a `seq` is never
            // reused within a feed, and the next ready snapshot is a baseline so a reconnect never hops.
            self.sessions = None;
            self.celebrate = None;
            self.baseline = true;
            return true;
        }

        let sessions = snapshot.sessions;
        let seen = self.max_seq;
        let newest = sessions.iter().filter_map(|s| s.finish.map(|f| f.seq)).max();
        let fresh_success = sessions
            .iter()
            .filter_map(|s| s.finish.map(|f| (s, f)))
            .filter(|(_, f)| f.outcome == Outcome::Succeeded && seen.is_none_or(|m| f.seq > m))
            .max_by(|(a, f), (b, g)| f.seq.cmp(&g.seq).then_with(|| b.token.cmp(&a.token)))
            .map(|(s, _)| s.token.clone());
        self.max_seq = seen.max(newest);

        let busy = sessions.iter().any(|s| s.waiting() || s.working() || s.failed());
        if busy {
            // Anything above Celebrate ends the hop for good, so a job that starts during it does not leave a
            // half-finished hop to resume later.
            self.celebrate = None;
        } else if let Some(token) = fresh_success.filter(|_| !self.baseline) {
            // Several successes in one snapshot make one hop, on the newest of them.
            self.celebrate = Some((token, now + CELEBRATE));
        }
        self.baseline = false;
        self.sessions = Some(sessions);
        true
    }

    /// What the panel should show at `now`.
    pub fn present(&self, now: Instant) -> Presentation {
        let Some(sessions) = &self.sessions else {
            return Presentation {
                pose: Pose::Idle,
                badge: Badge::None,
                attention: 0,
                running: 0,
                target: None,
                label: NOT_CONNECTED.to_string(),
            };
        };
        let waiting = sessions.iter().filter(|s| s.waiting()).count();
        let failed = sessions.iter().filter(|s| s.failed()).count();
        let running = sessions.iter().filter(|s| s.working()).count();
        let attention = waiting + failed;

        let (pose, badge, target, label) = if let Some(s) = oldest(sessions.iter().filter(|s| s.waiting())) {
            let badge = if s.state == SessionState::Approval { Badge::Approval } else { Badge::Question };
            (Pose::Wait, badge, Some(s.token.clone()), format!("{} you.", count(attention, "session needs", "sessions need")))
        } else if let Some(s) = oldest(sessions.iter().filter(|s| s.failed())) {
            (Pose::Error, Badge::Error, Some(s.token.clone()), format!("{} failed.", count(failed, "session", "sessions")))
        } else if let Some(s) = oldest(sessions.iter().filter(|s| s.working())) {
            (Pose::Work, Badge::None, Some(s.token.clone()), format!("{} running.", count(running, "session", "sessions")))
        } else if let Some((token, _)) = self.celebrate.as_ref().filter(|(_, until)| now < *until) {
            (Pose::Celebrate, Badge::None, Some(token.clone()), "Nothing running.".to_string())
        } else {
            (Pose::Idle, Badge::None, None, "Nothing running.".to_string())
        };
        Presentation { pose, badge, attention, running, target, label }
    }

    /// When the presentation next changes without a new snapshot: the end of a hop, or `None`.
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        // `apply` drops the hop whenever anything outranks it, so a pending hop is always the one on screen.
        self.celebrate.as_ref().map(|(_, until)| *until).filter(|until| *until > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_700_000_000_000;

    fn s(token: &str, state: SessionState, since: Option<i64>, finish: Option<(u64, Outcome)>) -> BuddySession {
        BuddySession {
            token: token.to_string(),
            state,
            since,
            finish: finish.map(|(seq, outcome)| Finish { seq, outcome }),
        }
    }

    fn snap(feed: &str, rev: u64, sessions: Vec<BuddySession>) -> BuddySnapshot {
        BuddySnapshot { feed: feed.to_string(), rev, ready: true, sessions }
    }

    /// A reducer that has taken an empty baseline from feed "f" at rev 0.
    fn started(now: Instant) -> Reducer {
        let mut r = Reducer::new();
        assert!(r.apply(snap("f", 0, vec![]), now));
        r
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    use Outcome::{Failed, Interrupted, Succeeded};
    use SessionState::{Approval, Idle, Input, Working};

    // ---- every row of the table ----

    #[test]
    fn row_waiting_shows_wait_with_the_badge_of_the_oldest() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("b", Input, Some(T0 + 5), None), s("a", Approval, Some(T0 + 9), None)]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.badge, p.target.as_deref()), (Pose::Wait, Badge::Question, Some("b")));
        assert_eq!((p.attention, p.running), (2, 0));
        assert_eq!(p.label, "2 sessions need you.");

        r.apply(snap("f", 2, vec![s("a", Approval, Some(T0 + 9), None)]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.badge, p.target.as_deref()), (Pose::Wait, Badge::Approval, Some("a")));
        assert_eq!(p.label, "1 session needs you.");
        assert_eq!(r.next_deadline(t), None);
    }

    #[test]
    fn row_failure_shows_error_on_the_oldest_failure() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(
            snap("f", 1, vec![s("y", Idle, Some(T0 + 2), Some((3, Failed))), s("x", Idle, Some(T0 + 1), Some((4, Failed)))]),
            t,
        );
        let p = r.present(t);
        assert_eq!((p.pose, p.badge, p.target.as_deref()), (Pose::Error, Badge::Error, Some("x")));
        assert_eq!((p.attention, p.running), (2, 0));
        assert_eq!(p.label, "2 sessions failed.");
    }

    #[test]
    fn row_working_shows_work_on_the_oldest_working() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(
            snap("f", 1, vec![s("p", Working, Some(T0 + 3), None), s("q", Working, Some(T0 + 1), None), s("r", Working, None, None)]),
            t,
        );
        let p = r.present(t);
        assert_eq!((p.pose, p.badge, p.target.as_deref()), (Pose::Work, Badge::None, Some("q")));
        assert_eq!((p.attention, p.running), (0, 3));
        assert_eq!(p.label, "3 sessions running.");
    }

    #[test]
    fn row_success_hops_for_900_ms_then_idles() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Working, Some(T0), None)]), t);
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.badge, p.target.as_deref()), (Pose::Celebrate, Badge::None, Some("a")));
        assert_eq!(r.next_deadline(t), Some(t + CELEBRATE));
        assert_eq!(r.present(t + ms(899)).pose, Pose::Celebrate);
        let p = r.present(t + ms(900));
        assert_eq!((p.pose, p.target, p.label.as_str()), (Pose::Idle, None, "Nothing running."));
        assert_eq!(r.next_deadline(t + ms(900)), None);
    }

    #[test]
    fn row_otherwise_idle() {
        let t = Instant::now();
        let r = started(t);
        let p = r.present(t);
        assert_eq!(p, Presentation {
            pose: Pose::Idle,
            badge: Badge::None,
            attention: 0,
            running: 0,
            target: None,
            label: "Nothing running.".into()
        });
    }

    #[test]
    fn singular_labels() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Working, None, None)]), t);
        assert_eq!(r.present(t).label, "1 session running.");
        r.apply(snap("f", 2, vec![s("a", Idle, None, Some((1, Failed)))]), t);
        assert_eq!(r.present(t).label, "1 session failed.");
    }

    // ---- priority, ordering ----

    #[test]
    fn priority_wait_over_error_over_work() {
        let t = Instant::now();
        let mut r = started(t);
        let all = vec![
            s("w", Working, Some(T0), None),
            s("e", Idle, Some(T0), Some((1, Failed))),
            s("q", Input, Some(T0 + 100), None),
        ];
        r.apply(snap("f", 1, all), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.target.as_deref(), p.attention, p.running), (Pose::Wait, Some("q"), 2, 1));
        assert_eq!(p.label, "2 sessions need you.");

        r.apply(snap("f", 2, vec![s("w", Working, Some(T0), None), s("e", Idle, Some(T0), Some((1, Failed)))]), t);
        assert_eq!(r.present(t).pose, Pose::Error);
        r.apply(snap("f", 3, vec![s("w", Working, Some(T0), None)]), t);
        assert_eq!(r.present(t).pose, Pose::Work);
    }

    #[test]
    fn ties_on_since_go_to_the_smallest_token() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("zz", Input, Some(T0), None), s("aa", Approval, Some(T0), None)]), t);
        let p = r.present(t);
        assert_eq!((p.target.as_deref(), p.badge), (Some("aa"), Badge::Approval));
        // Both unknown: still the token decides.
        r.apply(snap("f", 2, vec![s("m", Working, None, None), s("k", Working, None, None)]), t);
        assert_eq!(r.present(t).target.as_deref(), Some("k"));
    }

    #[test]
    fn unknown_since_sorts_last() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Input, None, None), s("b", Input, Some(T0 + 1_000_000), None)]), t);
        assert_eq!(r.present(t).target.as_deref(), Some("b"));
        // A negative time is still a known time, and older than anything unknown.
        r.apply(snap("f", 2, vec![s("a", Working, None, None), s("b", Working, Some(-5), None)]), t);
        assert_eq!(r.present(t).target.as_deref(), Some("b"));
    }

    // ---- celebrate ----

    #[test]
    fn a_baseline_never_celebrates() {
        let t = Instant::now();
        let mut r = Reducer::new();
        r.apply(snap("f", 0, vec![s("a", Idle, Some(T0), Some((7, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
        assert_eq!(r.next_deadline(t), None);
        // The baseline recorded seq 7, so re-sending it later still does not hop.
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((7, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
        // A lower seq never hops either.
        r.apply(snap("f", 2, vec![s("b", Idle, Some(T0), Some((5, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
        // The next real success does.
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), Some((8, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
    }

    #[test]
    fn a_vanished_session_never_celebrates() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Working, Some(T0), None)]), t);
        r.apply(snap("f", 2, vec![]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.target), (Pose::Idle, None));
        assert_eq!(r.next_deadline(t), None);
    }

    #[test]
    fn interrupted_and_failed_runs_never_celebrate() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Working, Some(T0), None)]), t);
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((1, Interrupted)))]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
        assert_eq!(r.next_deadline(t), None);
        r.apply(snap("f", 3, vec![s("a", Working, Some(T0), None)]), t);
        r.apply(snap("f", 4, vec![s("a", Idle, Some(T0), Some((2, Failed)))]), t);
        assert_eq!(r.present(t).pose, Pose::Error);
        assert_eq!(r.next_deadline(t), None);
    }

    #[test]
    fn a_run_between_two_snapshots_hops_once() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), None)]), t);
        // The job started and finished between snapshots: the state never read Working.
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
        let later = t + ms(1000);
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), later);
        assert_eq!(r.present(later).pose, Pose::Idle);
    }

    #[test]
    fn two_successes_together_hop_once_on_the_newest() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Working, Some(T0), None), s("b", Working, Some(T0), None)]), t);
        r.apply(
            snap("f", 2, vec![s("a", Idle, Some(T0), Some((4, Succeeded))), s("b", Idle, Some(T0), Some((3, Succeeded)))]),
            t,
        );
        let p = r.present(t);
        assert_eq!((p.pose, p.target.as_deref()), (Pose::Celebrate, Some("a")));
        assert_eq!(r.next_deadline(t), Some(t + CELEBRATE));
        let later = t + ms(950);
        r.apply(
            snap("f", 3, vec![s("a", Idle, Some(T0), Some((4, Succeeded))), s("b", Idle, Some(T0), Some((3, Succeeded)))]),
            later,
        );
        assert_eq!(r.present(later).pose, Pose::Idle);
    }

    #[test]
    fn the_same_seq_twice_hops_once_and_does_not_extend_the_hop() {
        let t = Instant::now();
        let mut r = started(t);
        let done = || vec![s("a", Idle, Some(T0), Some((1, Succeeded)))];
        r.apply(snap("f", 1, done()), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
        r.apply(snap("f", 2, done()), t + ms(500));
        assert_eq!(r.next_deadline(t + ms(500)), Some(t + CELEBRATE));
        assert_eq!(r.present(t + ms(900)).pose, Pose::Idle);
        r.apply(snap("f", 3, done()), t + ms(2000));
        assert_eq!(r.present(t + ms(2000)).pose, Pose::Idle);
    }

    #[test]
    fn a_new_job_during_the_hop_interrupts_it_for_good() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
        let t1 = t + ms(300);
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((1, Succeeded))), s("b", Working, Some(T0), None)]), t1);
        let p = r.present(t1);
        assert_eq!((p.pose, p.target.as_deref()), (Pose::Work, Some("b")));
        assert_eq!(r.next_deadline(t1), None);
        // b stops without a finish (removed) inside the old 900 ms: the old hop does not come back.
        let t2 = t + ms(400);
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t2);
        assert_eq!(r.present(t2).pose, Pose::Idle);
    }

    #[test]
    fn a_success_while_another_job_runs_never_hops_later() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Succeeded))), s("b", Working, Some(T0), None)]), t);
        assert_eq!(r.present(t).pose, Pose::Work);
        // b goes idle with no finish of its own: a's old success is not news any more.
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((1, Succeeded))), s("b", Idle, Some(T0), None)]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
    }

    #[test]
    fn a_success_beside_a_failure_does_not_hop() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((2, Succeeded))), s("b", Idle, Some(T0), Some((1, Failed)))]), t);
        assert_eq!(r.present(t).pose, Pose::Error);
        // Opening b acknowledges it; a's success is already old.
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((2, Succeeded))), s("b", Idle, Some(T0), None)]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
    }

    #[test]
    fn a_failure_then_a_success_in_one_session_hops_and_never_droops() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Failed)))]), t);
        assert_eq!(r.present(t).pose, Pose::Error);
        // The retry clears the finish (started), then succeeds.
        r.apply(snap("f", 2, vec![s("a", Working, Some(T0), None)]), t);
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), Some((2, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
        assert_eq!(r.present(t + CELEBRATE).pose, Pose::Idle);
    }

    // ---- failures ----

    #[test]
    fn two_failures_clear_one_at_a_time() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(
            snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Failed))), s("b", Idle, Some(T0 + 1), Some((2, Failed)))]),
            t,
        );
        let p = r.present(t);
        assert_eq!((p.pose, p.target.as_deref(), p.attention), (Pose::Error, Some("a"), 2));
        // The user opens a: the feed drops its finish.
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), None), s("b", Idle, Some(T0 + 1), Some((2, Failed)))]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.target.as_deref(), p.attention, p.label.as_str()), (Pose::Error, Some("b"), 1, "1 session failed."));
        // b is deleted.
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), None)]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.attention, p.target), (Pose::Idle, 0, None));
    }

    #[test]
    fn a_failed_finish_on_a_busy_session_is_not_a_failure() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Working, Some(T0), Some((1, Failed)))]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.attention, p.running), (Pose::Work, 0, 1));
        r.apply(snap("f", 2, vec![s("a", Approval, Some(T0), Some((1, Failed)))]), t);
        let p = r.present(t);
        assert_eq!((p.pose, p.badge, p.attention), (Pose::Wait, Badge::Approval, 1));
    }

    // ---- feed, rev, ready ----

    #[test]
    fn an_old_rev_is_ignored() {
        let t = Instant::now();
        let mut r = started(t);
        assert!(r.apply(snap("f", 5, vec![s("a", Working, Some(T0), None)]), t));
        assert!(!r.apply(snap("f", 5, vec![s("a", Input, Some(T0), None)]), t));
        assert!(!r.apply(snap("f", 4, vec![]), t));
        assert_eq!(r.present(t).pose, Pose::Work);
        assert!(r.apply(snap("f", 6, vec![]), t));
        assert_eq!(r.present(t).pose, Pose::Idle);
    }

    #[test]
    fn a_new_feed_resets_and_starts_with_a_baseline() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 9, vec![s("a", Idle, Some(T0), Some((50, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
        // A new feed counts from scratch: a low rev is accepted and its first snapshot is a baseline.
        assert!(r.apply(snap("g", 0, vec![s("x", Idle, Some(T0), Some((1, Succeeded)))]), t));
        let p = r.present(t);
        assert_eq!((p.pose, p.target), (Pose::Idle, None));
        assert_eq!(r.next_deadline(t), None);
        // Its own seq counter is compared only with itself.
        r.apply(snap("g", 1, vec![s("x", Idle, Some(T0), Some((2, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
        // Going back to the old feed is also a new feed, so it baselines again.
        assert!(r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((51, Succeeded)))]), t));
        assert_eq!(r.present(t).pose, Pose::Idle);
    }

    #[test]
    fn not_ready_shows_not_connected_and_the_reconnect_is_a_baseline() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Input, Some(T0), None)]), t);
        let mut off = snap("f", 2, vec![s("a", Input, Some(T0), None)]);
        off.ready = false;
        assert!(r.apply(off, t));
        let p = r.present(t);
        assert_eq!(p, Presentation {
            pose: Pose::Idle,
            badge: Badge::None,
            attention: 0,
            running: 0,
            target: None,
            label: NOT_CONNECTED.into()
        });
        // A finish that arrives with the reconnect never hops.
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
        r.apply(snap("f", 4, vec![s("a", Idle, Some(T0), Some((2, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);
    }

    #[test]
    fn not_ready_ends_a_hop() {
        let t = Instant::now();
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        assert_eq!(r.next_deadline(t), Some(t + CELEBRATE));
        let mut off = snap("f", 2, vec![]);
        off.ready = false;
        r.apply(off, t);
        assert_eq!(r.next_deadline(t), None);
        assert_eq!(r.present(t).label, NOT_CONNECTED);
    }

    #[test]
    fn a_fresh_or_reset_reducer_is_not_connected_and_takes_any_rev() {
        let t = Instant::now();
        let mut r = Reducer::new();
        assert_eq!(r.present(t).label, NOT_CONNECTED);
        assert_eq!(r.next_deadline(t), None);
        r.apply(snap("f", 10, vec![s("a", Working, None, None)]), t);
        r.reset();
        assert_eq!(r.present(t).label, NOT_CONNECTED);
        assert!(r.apply(snap("f", 3, vec![s("a", Idle, None, Some((1, Succeeded)))]), t));
        // After a reset the first snapshot is a baseline again.
        assert_eq!(r.present(t).pose, Pose::Idle);
    }

    #[test]
    fn a_default_reducer_also_baselines() {
        // Tauri's managed state may build the reducer through `Default`; it must not skip the baseline.
        let t = Instant::now();
        let mut r = Reducer::default();
        r.apply(snap("f", 0, vec![s("a", Idle, None, Some((1, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Idle);
    }

    // ---- cold-start twins: the first snapshot already holds jobs ----

    #[test]
    fn cold_start_with_jobs_already_in_every_state() {
        let t = Instant::now();
        let cases: [(BuddySession, Pose, Badge, usize, usize); 5] = [
            (s("a", Working, Some(T0), None), Pose::Work, Badge::None, 0, 1),
            (s("a", Approval, Some(T0), None), Pose::Wait, Badge::Approval, 1, 0),
            (s("a", Input, Some(T0), None), Pose::Wait, Badge::Question, 1, 0),
            // A failure the feed saw live before the Buddy's first snapshot still needs the user.
            (s("a", Idle, Some(T0), Some((3, Failed))), Pose::Error, Badge::Error, 1, 0),
            (s("a", Idle, Some(T0), Some((3, Succeeded))), Pose::Idle, Badge::None, 0, 0),
        ];
        for (session, pose, badge, attention, running) in cases {
            let mut r = Reducer::new();
            r.apply(snap("f", 0, vec![session.clone()]), t);
            let p = r.present(t);
            assert_eq!((p.pose, p.badge, p.attention, p.running), (pose, badge, attention, running), "{session:?}");
            assert_eq!(r.next_deadline(t), None, "{session:?}");
        }
    }

    // ---- status by operation grid ----

    /// The spec's table for one session, written out independently of the reducer.
    fn expected(state: SessionState, finish: Option<Outcome>, fresh: bool) -> (Pose, Badge, usize, usize) {
        match (state, finish) {
            (Approval, _) => (Pose::Wait, Badge::Approval, 1, 0),
            (Input, _) => (Pose::Wait, Badge::Question, 1, 0),
            (Working, _) => (Pose::Work, Badge::None, 0, 1),
            (Idle, Some(Failed)) => (Pose::Error, Badge::Error, 1, 0),
            (Idle, Some(Succeeded)) if fresh => (Pose::Celebrate, Badge::None, 0, 0),
            (Idle, _) => (Pose::Idle, Badge::None, 0, 0),
        }
    }

    #[test]
    fn status_by_operation_grid() {
        let states = [Approval, Input, Working, Idle];
        let finishes = [None, Some(Succeeded), Some(Failed), Some(Interrupted)];
        for from in states {
            for finish in finishes {
                let cell = format!("{from:?} with {finish:?}");
                let fin = finish.map(|o| (1, o));
                let mut t = Instant::now();
                let mut r = started(t);
                let mut rev = 0;
                let mut send = |r: &mut Reducer, sessions: Vec<BuddySession>, at: Instant| {
                    rev += 1;
                    assert!(r.apply(snap("f", rev, sessions), at));
                };
                let look = |r: &Reducer, at: Instant| {
                    let p = r.present(at);
                    (p.pose, p.badge, p.attention, p.running)
                };

                // Appears, with a finish the reducer has not seen.
                send(&mut r, vec![s("a", from, Some(T0), fin)], t);
                assert_eq!(look(&r, t), expected(from, finish, true), "appears: {cell}");

                // Changes to each other state, keeping the same (now old) finish.
                for to in states.into_iter().filter(|to| *to != from) {
                    t += ms(1000);
                    send(&mut r, vec![s("a", to, Some(T0), fin)], t);
                    assert_eq!(look(&r, t), expected(to, finish, false), "{cell} -> {to:?}");
                }

                // Changes to each other state with a new finish of the same kind.
                for (n, to) in states.into_iter().filter(|to| *to != from).enumerate() {
                    t += ms(1000);
                    send(&mut r, vec![s("a", from, Some(T0), None)], t);
                    t += ms(1000);
                    let fresh = finish.map(|o| (10 + n as u64, o));
                    send(&mut r, vec![s("a", to, Some(T0), fresh)], t);
                    assert_eq!(look(&r, t), expected(to, finish, true), "{cell} -> {to:?} with a new finish");
                }

                // Disappears.
                t += ms(1000);
                send(&mut r, vec![s("a", from, Some(T0), fin)], t);
                send(&mut r, vec![], t);
                let p = r.present(t);
                assert_eq!((p.pose, p.attention, p.running, p.target), (Pose::Idle, 0, 0, None), "disappears: {cell}");

                // Is reset.
                send(&mut r, vec![s("a", from, Some(T0), fin)], t);
                r.reset();
                assert_eq!(r.present(t).label, NOT_CONNECTED, "reset: {cell}");
                assert_eq!(r.next_deadline(t), None, "reset: {cell}");
            }
        }
    }

    #[test]
    fn surprising_cells() {
        let t = Instant::now();
        // Failed, then working again: the failure no longer shows.
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Failed)))]), t);
        r.apply(snap("f", 2, vec![s("a", Working, Some(T0), Some((1, Failed)))]), t);
        assert_eq!((r.present(t).pose, r.present(t).attention), (Pose::Work, 0));

        // Approval straight to idle with a success: it hops.
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Approval, Some(T0), None)]), t);
        r.apply(snap("f", 2, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        assert_eq!(r.present(t).pose, Pose::Celebrate);

        // Working with an old success still attached: working, and finishing without a new seq never hops.
        let mut r = started(t);
        r.apply(snap("f", 1, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t);
        let t1 = t + ms(1000);
        r.apply(snap("f", 2, vec![s("a", Working, Some(T0), Some((1, Succeeded)))]), t1);
        assert_eq!(r.present(t1).pose, Pose::Work);
        r.apply(snap("f", 3, vec![s("a", Idle, Some(T0), Some((1, Succeeded)))]), t1);
        assert_eq!(r.present(t1).pose, Pose::Idle);
    }

    // ---- invariant sweep ----

    /// A small fixed-seed generator, so the sweep repeats exactly and needs no new dependency.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    #[test]
    fn invariant_sweep() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let tokens = ["tok-alpha", "tok-bravo", "tok-charlie", "tok-delta", "tok-echo", "tok-foxtrot"];
        let feeds = ["feed-one", "feed-two"];
        let start = Instant::now();
        let mut now = start;
        let mut r = Reducer::new();
        let mut feed = 0usize;
        let mut rev = 0u64;
        let mut seq = 0u64;
        let mut hops = 0usize;
        let mut last_pose = Pose::Idle;
        let mut current: Vec<BuddySession> = Vec::new();

        for step in 0..50_000 {
            now += ms(rng.below(1500));
            match rng.below(100) {
                0 => r.reset(),
                1 => {
                    feed = 1 - feed;
                    rev = rng.below(3);
                    seq = 0;
                }
                _ => {}
            }
            // Mostly rising revs, sometimes a repeat or a stale one.
            rev = match rng.below(20) {
                0 => rev.saturating_sub(1),
                1 => rev,
                _ => rev + 1,
            };
            let ready = rng.below(25) != 0;
            let mut sessions = Vec::new();
            for token in tokens {
                if rng.below(3) == 0 {
                    continue;
                }
                let state = [Approval, Input, Working, Idle][rng.below(4) as usize];
                let finish = match rng.below(5) {
                    0 | 1 => None,
                    k => {
                        if rng.below(2) == 0 {
                            seq += 1;
                        }
                        Some(Finish { seq: seq.max(1), outcome: [Succeeded, Failed, Interrupted][k as usize - 2] })
                    }
                };
                let since = if rng.below(4) == 0 { None } else { Some(T0 + rng.below(10) as i64) };
                sessions.push(BuddySession { token: token.to_string(), state, since, finish });
            }
            let snapshot = BuddySnapshot { feed: feeds[feed].to_string(), rev, ready, sessions: sessions.clone() };
            if r.apply(snapshot, now) {
                current = sessions;
            }

            let p = r.present(now);
            let ctx = format!("step {step}: {p:?}");
            if r.sessions.is_none() {
                assert_eq!((p.pose, p.label.as_str(), p.target.as_ref()), (Pose::Idle, NOT_CONNECTED, None), "{ctx}");
                last_pose = p.pose;
                continue;
            }
            let waiting = current.iter().filter(|s| s.waiting()).count();
            let failed = current.iter().filter(|s| s.failed()).count();
            let working = current.iter().filter(|s| s.working()).count();
            assert_eq!(p.attention, waiting + failed, "{ctx}");
            assert_eq!(p.running, working, "{ctx}");
            if p.pose == Pose::Celebrate {
                assert_eq!(waiting + failed + working, 0, "{ctx}");
                assert!(r.next_deadline(now).is_some(), "{ctx}");
                if last_pose != Pose::Celebrate {
                    hops += 1;
                }
            } else if let Some(target) = &p.target {
                assert!(current.iter().any(|s| &s.token == target), "{ctx}");
            }
            assert_eq!(p.target.is_none(), p.pose == Pose::Idle, "{ctx}");
            for token in tokens.iter().chain(feeds.iter()) {
                assert!(!p.label.contains(token), "{ctx}");
            }
            if let Some(deadline) = r.next_deadline(now) {
                assert!(deadline > now && deadline <= now + CELEBRATE, "{ctx}");
            }
            last_pose = p.pose;
        }
        // The sweep is only worth something if it reached the rare pose.
        assert!(hops > 10, "only {hops} hops in the sweep");
    }

    #[test]
    fn a_snapshot_in_the_contract_shape_parses() {
        let text = r#"{"feed":"f1","rev":3,"ready":true,"sessions":[
            {"token":"t1","state":"approval","since":1700000000000,"finish":null},
            {"token":"t2","state":"idle","since":null,"finish":{"seq":4,"outcome":"failed"}}]}"#;
        let snap: BuddySnapshot = serde_json::from_str(text).unwrap();
        assert_eq!(snap.rev, 3);
        assert_eq!(snap.sessions[0].state, SessionState::Approval);
        assert_eq!(snap.sessions[1].since, None);
        assert_eq!(snap.sessions[1].finish, Some(Finish { seq: 4, outcome: Outcome::Failed }));
    }
}
