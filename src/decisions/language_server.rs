//! The cells and the answers of `language_server.tsv`, which `rattle/language_server` proves.

use super::decision;

decision! {
    /// What ends the wait, if the server says no more. The time without progress ends it in any case.
    pub(crate) answers Until {
        /// The time that the caller gives to a server without progress.
        Standstill = "standstill",
        /// The short time in which a server that reports its work begins to.
        Onset = "onset",
        /// The short time in which another work begins after the last one.
        Quiet = "quiet",
    }
}

decision! {
    /// What the server said of its loading so far.
    pub(crate) cells Loading in "language_server.tsv" "wait" {
        /// It sends its state, and has not said that it is ready.
        says_its_state,
        /// It began a work.
        some_work,
        some_work_is_open,
    }
    gives Until
}

decision! {
    /// Why the wait for the server ended.
    pub answers ReadinessOutcome {
        /// The server sent `experimental/serverStatus` with `quiescent: true`.
        ServerReportedQuiescent = "server_reported_quiescent",
        /// It reports neither its state nor a work: there is nothing to wait for.
        NoProgressReported = "no_progress_reported",
        /// It does not send its state, and all the work that it began is done.
        AllProgressEnded = "all_progress_ended",
        /// It showed no progress for as long as the caller gives it, while a work was open or while it said that it
        /// was not ready. The caller goes on: this is a best effort, not a gate, and a request sent now may still
        /// race the server's own indexing.
        DeadlineExpired = "deadline_expired",
    }
}

decision! {
    /// The wait is over.
    pub(crate) cells Ending in "language_server.tsv" "end" {
        /// The server said so.
        is_ready,
        says_its_state,
        some_work,
        some_work_is_open,
    }
    gives ReadinessOutcome
}

decision! {
    /// What becomes of the call sites that are left.
    pub(crate) answers Next {
        Ask = "ask",
        /// The server is gone.
        Leave = "leave",
    }
}

decision! {
    /// The last two requests.
    pub(crate) cells Requests in "language_server.tsv" "next" {
        last_expired,
        one_before_expired,
    }
    gives Next
}

decision! {
    pub(crate) answers Merge {
        Merged = "merged",
        Nothing = "nothing_to_merge",
    }
}

decision! {
    /// What the server said of the files that no build target has.
    pub(crate) cells Links in "language_server.tsv" "report" {
        /// It has a file in no crate.
        some_unlinked,
        /// It has one that cargo puts in no target.
        some_linked_anyway,
    }
    gives Merge
}
