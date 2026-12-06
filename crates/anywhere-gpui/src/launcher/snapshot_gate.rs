use anywhere_protocol::{LauncherState, Revision, SessionId};

/// Orders snapshots for one active launcher session.
///
/// Core may publish several snapshots for the same revision as background
/// context arrives. A request result is accepted once its requested revision is
/// visible, while later snapshots are accepted only when their monotonic cursor
/// advances.
#[derive(Clone, Debug)]
pub struct SnapshotGate {
    session_id: SessionId,
    minimum_revision: Revision,
    cursor: Option<u64>,
}

impl SnapshotGate {
    pub fn new(session_id: SessionId) -> Self {
        Self {
            session_id,
            minimum_revision: 0,
            cursor: None,
        }
    }

    pub fn begin_request(&mut self, revision: Revision) {
        self.minimum_revision = self.minimum_revision.max(revision);
    }

    pub fn cursor(&self) -> u64 {
        self.cursor.unwrap_or(0)
    }

    pub fn accept(&mut self, state: &LauncherState) -> bool {
        let cursor = state.cursor();
        if state.session_id != self.session_id
            || state.revision < self.minimum_revision
            || self.cursor.is_some_and(|current| cursor <= current)
        {
            return false;
        }
        self.cursor = Some(cursor);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(session: SessionId, revision: Revision, snapshot_seq: u32) -> LauncherState {
        LauncherState {
            session_id: session,
            revision,
            snapshot_seq,
            ..Default::default()
        }
    }

    #[test]
    fn accepts_only_monotonic_snapshots_for_the_reserved_session() {
        let mut gate = SnapshotGate::new(7);
        assert!(!gate.accept(&state(8, 1, 2)));
        assert!(gate.accept(&state(7, 1, 2)));
        assert!(!gate.accept(&state(7, 1, 1)));
        assert!(gate.accept(&state(7, 1, 3)));
        assert!(gate.accept(&state(7, 2, 0)));
        assert!(!gate.accept(&state(7, 1, 9)));
    }

    #[test]
    fn accepts_the_initial_zero_cursor_once() {
        let mut gate = SnapshotGate::new(7);
        assert_eq!(gate.cursor(), 0);
        assert!(gate.accept(&state(7, 0, 0)));
        assert_eq!(gate.cursor(), 0);
        assert!(!gate.accept(&state(7, 0, 0)));
    }

    #[test]
    fn a_new_request_rejects_snapshots_before_its_revision() {
        let mut gate = SnapshotGate::new(3);
        assert!(gate.accept(&state(3, 2, 0)));
        gate.begin_request(4);
        assert!(!gate.accept(&state(3, 3, 20)));
        assert!(gate.accept(&state(3, 4, 0)));
        assert!(gate.accept(&state(3, 4, 1)));
    }

    #[test]
    fn snapshot_gate_matches_the_ordering_contract_in_every_delivery_order() {
        #[derive(Clone, Copy, Debug)]
        enum Arrival {
            Begin(Revision),
            Snapshot(SessionId, Revision, u32),
        }

        fn check_orders(events: &mut [Arrival], next: usize) {
            if next < events.len() {
                for index in next..events.len() {
                    events.swap(next, index);
                    check_orders(events, next + 1);
                    events.swap(next, index);
                }
                return;
            }

            let mut gate = SnapshotGate::new(7);
            let mut minimum = 0;
            let mut accepted = None;
            for (index, event) in events.iter().enumerate() {
                match *event {
                    Arrival::Begin(revision) => {
                        minimum = minimum.max(revision);
                        gate.begin_request(revision);
                    }
                    Arrival::Snapshot(session, revision, sequence) => {
                        let pair = (revision, sequence);
                        let expected = session == 7
                            && revision >= minimum
                            && accepted.is_none_or(|last| pair > last);
                        assert_eq!(
                            gate.accept(&state(session, revision, sequence)),
                            expected,
                            "delivery prefix {:?}",
                            &events[..=index]
                        );
                        if expected {
                            accepted = Some(pair);
                            assert!(
                                !gate.accept(&state(session, revision, sequence)),
                                "duplicate after delivery prefix {:?}",
                                &events[..=index]
                            );
                        }
                    }
                }
                let (revision, sequence) = accepted.unwrap_or_default();
                let cursor = gate.cursor();
                assert_eq!(
                    ((cursor >> 32) as u32, cursor as u32),
                    (revision, sequence),
                    "delivery prefix {:?}",
                    &events[..=index]
                );
            }
        }

        check_orders(
            &mut [
                Arrival::Begin(1),
                Arrival::Begin(2),
                Arrival::Snapshot(7, 0, u32::MAX),
                Arrival::Snapshot(7, 1, 0),
                Arrival::Snapshot(7, 2, 0),
                Arrival::Snapshot(7, 2, u32::MAX),
                Arrival::Snapshot(8, u32::MAX, u32::MAX),
            ],
            0,
        );
    }
}
