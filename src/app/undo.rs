//! Undo/redo for the expression input (R-67). Pure data, so the step rules are testable.
//!
//! Typing coalesces into one step per word: a new step starts at a pause, at a character that
//! isn't part of a name or number (`+`, space, `(`), and when typing switches between inserting
//! and deleting. Every programmatic change (keypad, history, recall, commit, paste) is a step
//! of its own, so Ctrl+Z after Enter brings the committed expression back.

/// Older steps are dropped beyond this.
const LIMIT: usize = 200;
/// Typing after a pause this long (seconds) starts a new step.
const PAUSE: f64 = 1.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub text: String,
    /// Char index.
    pub cursor: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Run {
    Insert,
    Delete,
}

#[derive(Default)]
pub struct Undo {
    done: Vec<Snapshot>,
    undone: Vec<Snapshot>,
    /// The typing run the last step belongs to, and when it was last extended.
    run: Option<(Run, f64)>,
}

impl Undo {
    /// A programmatic change from `before`: always its own step.
    pub fn push(&mut self, before: Snapshot) {
        self.run = None;
        self.add(before);
    }

    /// The user typed, turning `before` into `after` at time `now` (seconds).
    pub fn typed(&mut self, before: Snapshot, after: &Snapshot, now: f64) {
        let run = if after.text.chars().count() >= before.text.chars().count() {
            Run::Insert
        } else {
            Run::Delete
        };
        let new_word = run == Run::Insert
            && after
                .text
                .chars()
                .nth(after.cursor.wrapping_sub(1))
                .is_some_and(|c| !(c.is_alphanumeric() || c == '_' || c == '.'));
        let joins = !new_word && matches!(self.run, Some((r, t)) if r == run && now - t < PAUSE);
        self.run = Some((run, now));
        if joins {
            self.undone.clear();
        } else {
            self.add(before);
        }
    }

    fn add(&mut self, before: Snapshot) {
        self.undone.clear();
        self.done.push(before);
        if self.done.len() > LIMIT {
            self.done.remove(0);
        }
    }

    /// The state to go back to from `current`, if any.
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let prev = self.done.pop()?;
        self.undone.push(current);
        self.run = None;
        Some(prev)
    }

    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.undone.pop()?;
        self.done.push(current);
        self.run = None;
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> Snapshot {
        Snapshot {
            text: text.to_string(),
            cursor: text.chars().count(),
        }
    }

    /// Type `text` one char at a time, `gap` seconds apart, starting from `start`.
    fn type_str(u: &mut Undo, start: &str, text: &str, t: &mut f64, gap: f64) -> String {
        let mut cur = start.to_string();
        for c in text.chars() {
            let next = format!("{cur}{c}");
            u.typed(s(&cur), &s(&next), *t);
            *t += gap;
            cur = next;
        }
        cur
    }

    fn undo_all(u: &mut Undo, mut cur: String) -> Vec<String> {
        let mut seen = Vec::new();
        while let Some(prev) = u.undo(s(&cur)) {
            cur = prev.text;
            seen.push(cur.clone());
        }
        seen
    }

    #[test]
    fn typing_coalesces_per_word() {
        let mut u = Undo::default();
        let mut t = 0.0;
        let cur = type_str(&mut u, "", "12+34", &mut t, 0.1);
        assert_eq!(undo_all(&mut u, cur), ["12", ""]);
    }

    #[test]
    fn a_pause_starts_a_new_step() {
        let mut u = Undo::default();
        let mut t = 0.0;
        let cur = type_str(&mut u, "", "12", &mut t, 0.1);
        t += 2.0;
        let cur = type_str(&mut u, &cur, "34", &mut t, 0.1);
        assert_eq!(undo_all(&mut u, cur), ["12", ""]);
    }

    #[test]
    fn deleting_after_inserting_is_a_new_step() {
        let mut u = Undo::default();
        let mut t = 0.0;
        let cur = type_str(&mut u, "", "123", &mut t, 0.1);
        u.typed(s(&cur), &s("12"), t);
        u.typed(s("12"), &s("1"), t + 0.1);
        assert_eq!(undo_all(&mut u, "1".into()), ["123", ""]);
    }

    #[test]
    fn programmatic_changes_are_steps_and_commit_can_be_undone() {
        let mut u = Undo::default();
        let mut t = 0.0;
        let cur = type_str(&mut u, "", "sqrt", &mut t, 0.1);
        // Keypad inserts `(`, then typing continues: separate steps.
        u.push(s(&cur));
        let cur = type_str(&mut u, "sqrt(", "2)", &mut t, 0.1);
        // Enter commits and clears the input.
        u.push(s(&cur));
        assert_eq!(u.undo(s("")).unwrap().text, "sqrt(2)");
        assert_eq!(u.undo(s("sqrt(2)")).unwrap().text, "sqrt(2");
        assert_eq!(u.undo(s("sqrt(2")).unwrap().text, "sqrt(");
        assert_eq!(u.undo(s("sqrt(")).unwrap().text, "sqrt");
    }

    #[test]
    fn redo_replays_and_new_edits_clear_it() {
        let mut u = Undo::default();
        u.push(s(""));
        u.push(s("1"));
        assert_eq!(u.undo(s("1+2")).unwrap().text, "1");
        assert_eq!(u.undo(s("1")).unwrap().text, "");
        assert_eq!(u.undo(s("")), None);
        assert_eq!(u.redo(s("")).unwrap().text, "1");
        assert_eq!(u.redo(s("1")).unwrap().text, "1+2");
        assert_eq!(u.redo(s("1+2")), None);
        u.undo(s("1+2"));
        u.typed(s("1"), &s("15"), 0.0);
        assert_eq!(u.redo(s("15")), None);
    }

    #[test]
    fn typing_right_after_undo_is_a_new_step() {
        let mut u = Undo::default();
        let mut t = 0.0;
        let cur = type_str(&mut u, "", "12", &mut t, 0.1);
        let back = u.undo(s(&cur)).unwrap().text;
        let cur = type_str(&mut u, &back, "5", &mut t, 0.1);
        assert_eq!(undo_all(&mut u, cur), [""]);
    }

    #[test]
    fn the_stack_is_bounded() {
        let mut u = Undo::default();
        for i in 0..LIMIT + 50 {
            u.push(s(&i.to_string()));
        }
        assert_eq!(undo_all(&mut u, "x".into()).len(), LIMIT);
    }
}
