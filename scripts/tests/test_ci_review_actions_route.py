"""#635: trusted workflow_run admission and handoff to the actual Pipeline verifier."""

from copy import deepcopy
from unittest import TestCase

from scripts import ci_review_actions as actions, ci_review_budget
from scripts.tests.test_ci_review_actions import (
    API, BRANCH, HEAD, MAIN, ORIGIN, PREFIX, REPO, SOURCE, jobs, review,
)
from scripts.tests.test_ci_review_required import resolver


class RouteAPI(API):
    """Only GETs to the resolver's REST interface. No workflow or model is launched."""

    def __init__(self):
        super().__init__()
        self.pipeline = deepcopy(SOURCE)
        self.jobs[2]["steps"][0]["name"] = "Verdict approve"
        self.trusted = [self.run]
        self.ordinary = []
        self.steps = {7: self.jobs}
        self.extra = 0

    def request(self, method, path):
        assert method == "GET"
        if path == f"{PREFIX}/actions/runs/{SOURCE['id']}":
            return deepcopy(self.pipeline)
        for name, rows in [("claude-review", self.ordinary),
                           ("claude-actions-review", self.trusted)]:
            size = ci_review_budget.PER_PAGE
            prefix = f"{PREFIX}/actions/workflows/{name}.yml/runs?per_page={size}&page="
            if path.startswith(prefix):
                start = (int(path[len(prefix):]) - 1) * size
                return {"total_count": len(rows) + self.extra,
                        "workflow_runs": deepcopy(rows[start:start + size])}
            for row in rows:
                if path == f"{PREFIX}/actions/runs/{row['id']}":
                    return deepcopy(row)
        return super().request(method, path)

    def records(self, path, key):
        for run_id, rows in self.steps.items():
            if path == f"{PREFIX}/actions/runs/{run_id}/attempts/1/jobs" and key == "jobs":
                return deepcopy(rows)
        return super().records(path, key)

    def add_ordinary(self, run_id, sha):
        self.ordinary.append({
            **review(run_id), "path": ".github/workflows/claude-review.yml",
            "event": "pull_request", "head_sha": sha, "head_branch": BRANCH,
            "pull_requests": [{"number": 629, "head": {"sha": sha}}],
        })
        self.steps[run_id] = [{**job, "head_sha": sha} for job in jobs(run_id)[:2]]


class ActionsRouteTests(TestCase):
    def setUp(self):
        self.api = RouteAPI()
        self.event = {"repository": ORIGIN, "workflow_run": deepcopy(self.api.run)}
        namespace = resolver()
        self.verify = namespace["_source_run"]
        self.bad_pipeline = namespace["PostMergeError"]

    def resolve(self):
        return actions.resolve_review(self.event, REPO, self.api, self.verify)

    def budget(self):
        self.api.run.update(status="in_progress", conclusion=None)
        return actions.review_budget({"repository": ORIGIN, "workflow_run": deepcopy(SOURCE)},
                                     REPO, self.api, self.verify, 7)

    def test_only_the_triggering_pipeline_head_is_returned(self):
        request = self.resolve()
        self.assertEqual((request.number, request.head, request.pipeline, request.attempt),
                         (629, HEAD, SOURCE["id"], 1))
        self.assertNotEqual(request.head, MAIN)

    def test_the_resolver_rechecks_latest_attempt_and_the_actual_jobs(self):
        self.api.pipeline["run_attempt"] = 2
        with self.assertRaises((actions.Refused, self.bad_pipeline)):
            self.resolve()
        self.api.pipeline = deepcopy(SOURCE)
        original = self.api.records

        def red_jobs(path, key):
            rows = original(path, key)
            if path.endswith("/jobs?filter=all"):
                rows[0]["conclusion"] = "failure"
            return rows
        self.api.records = red_jobs
        with self.assertRaises(self.bad_pipeline):
            self.resolve()

    def test_event_and_receipt_must_describe_the_same_review(self):
        # GitHub's webhook and the REST list have different optional attributes.
        self.event["workflow_run"]["unrelated_field"] = True
        self.assertEqual(self.resolve().head, HEAD)
        for delta in [{"head_sha": HEAD}, {"conclusion": "failure"}, {"run_attempt": 2},
                      {"event": "pull_request"}, {"display_title": self.api.run["display_title"] + "x"}]:
            self.event["workflow_run"] = {**self.api.run, **delta}
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                self.resolve()

    def test_newer_blocked_failed_skipped_or_pending_review_prevents_stale_approve(self):
        self.api.steps[8] = jobs(8)
        for delta in [{}, {"conclusion": "failure"}, {"conclusion": "skipped"},
                      {"status": "queued", "conclusion": None}]:
            self.api.trusted = [self.api.run, {**review(8), **delta}]
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                self.resolve()

    def test_no_block_approval_fallback_or_changed_pr(self):
        self.api.jobs[2]["steps"][0]["name"] = "Verdict block"
        with self.assertRaises(actions.Refused):
            self.resolve()
        self.api.jobs[2]["steps"][0]["name"] = "Verdict approve"
        self.api.pr["head"]["sha"] = MAIN
        with self.assertRaises(actions.Refused):
            self.resolve()

    def test_budget_counts_both_routes_and_honors_the_label_once(self):
        for run_id in (2, 3):
            self.api.add_ordinary(run_id, str(run_id) * 40)
        old = {**review(4), "display_title": review(4)["display_title"].replace(HEAD, "4" * 40)}
        self.api.trusted.append(old)
        self.api.steps[4] = jobs(4)
        # A capped ordinary run on the current head cannot reset prior rounds.
        self.api.add_ordinary(6, HEAD)
        self.api.steps[6][1].update(conclusion="skipped", steps=[])
        self.assertEqual(self.budget(), {"skip": "true", "round": 4, "cap": 3,
                                        "reviewed_sha": "4" * 40})
        self.api.pr["labels"] = [{"name": "claude-rereview"}]
        self.assertEqual(self.budget()["skip"], "false")
        self.api.add_ordinary(5, "5" * 40)
        self.assertEqual(self.budget()["skip"], "true")
        self.api.run.update(status="completed", conclusion="success")
        with self.assertRaises(actions.Refused):
            self.resolve()

    def test_skipped_dependabot_review_does_not_count_but_same_head_review_holds(self):
        self.api.add_ordinary(5, HEAD)
        self.api.ordinary[0]["conclusion"] = "skipped"
        self.assertEqual(self.budget()["round"], 1)
        self.api.ordinary[0]["conclusion"] = "success"
        with self.assertRaises(actions.Refused):
            self.budget()
        self.api.run.update(status="completed", conclusion="success")
        with self.assertRaises(actions.Refused):
            self.resolve()

    def test_successful_ordinary_run_with_skipped_model_spends_no_round(self):
        # Dependabot skips both jobs. At the cap only the model skips.
        self.api.add_ordinary(5, HEAD)
        budget, model = self.api.steps[5]
        model.update(conclusion="skipped", steps=[])
        for conclusion in ("skipped", "success"):
            with self.subTest(budget=conclusion):
                budget["conclusion"] = conclusion
                self.api.run.update(status="completed", conclusion="success")
                self.assertEqual(self.resolve().head, HEAD)
            with self.subTest(budget=conclusion, entry="dispatch"):
                self.assertEqual(self.budget(), {"skip": "false", "round": 1, "cap": 3,
                                                 "reviewed_sha": ""})

    def test_skips_cannot_hide_ambiguous_jobs_or_an_unbudgeted_review(self):
        self.api.add_ordinary(5, MAIN)
        budget, model = self.api.steps[5]
        skipped = {**model, "conclusion": "skipped", "steps": []}
        no_budget = {**budget, "conclusion": "skipped"}
        for case, rows in {
            "missing budget": [skipped],
            "duplicate budget": [budget, no_budget, skipped],
            "failed budget": [{**budget, "conclusion": "failure"}, skipped],
            "pending budget": [{**no_budget, "status": "queued"}, skipped],
            "missing model": [no_budget],
            "duplicate model": [budget, skipped, model],
            "pending model": [budget, {**skipped, "status": "queued"}],
            "wrong head": [budget, {**skipped, "head_sha": HEAD}],
            "unbudgeted model": [no_budget, model],
            "skipped action": [budget, {**model, "steps": [
                {**model["steps"][0], "conclusion": "skipped"}]}],
        }.items():
            with self.subTest(case=case):
                self.api.steps[5] = rows
                self.api.run.update(status="completed", conclusion="success")
                with self.assertRaises(actions.Refused):
                    self.resolve()
                with self.assertRaises(actions.Refused):
                    self.budget()

    def test_history_gaps_or_duplicate_run_ids_hold(self):
        self.api.extra = 1
        with self.assertRaises(actions.Refused):
            self.resolve()
        self.api.extra = 0
        self.api.trusted.append(deepcopy(self.api.run))
        with self.assertRaises(actions.Refused):
            self.resolve()

    def test_label_case_cannot_bypass_owner_hold(self):
        self.api.pr["labels"] = [{"name": "Hold"}]
        with self.assertRaises(actions.Refused):
            self.budget()

    def test_paginated_history_discovers_pending_review_at_the_end(self):
        for i in range(ci_review_budget.PER_PAGE):
            self.api.add_ordinary(100 + i, MAIN)
            self.api.ordinary[-1]["pull_requests"][0]["number"] = 1
        self.assertEqual(self.resolve().head, HEAD)
        self.api.add_ordinary(5, HEAD)
        self.api.ordinary[-1].update(status="queued", conclusion=None)
        with self.assertRaises(actions.Refused):
            self.resolve()

    def test_missing_ordinary_association_for_our_branch_cannot_hide_a_review(self):
        self.api.add_ordinary(5, MAIN)
        self.api.ordinary[0]["pull_requests"] = []
        with self.assertRaises(actions.Refused):
            self.resolve()
        self.api.ordinary[0]["conclusion"] = "skipped"
        self.assertEqual(self.resolve().head, HEAD)

    def test_malformed_association_cannot_hide_a_pending_or_completed_review(self):
        self.api.add_ordinary(5, HEAD)
        row = self.api.ordinary[0]
        for link in ({"number": "629"}, {"number": None}, {"number": True},
                     {"number": 0}, {"number": -1}, {}, None):
            for status, conclusion in (("queued", None), ("completed", "success")):
                row.update(status=status, conclusion=conclusion, pull_requests=[link])
                with self.subTest(link=link, status=status):
                    self.api.run.update(status="completed", conclusion="success")
                    with self.assertRaisesRegex(actions.Refused, "invalid ordinary PR association"):
                        self.resolve()
                    with self.assertRaisesRegex(actions.Refused, "invalid ordinary PR association"):
                        self.budget()

    def test_rerun_or_unmatched_title_cannot_authorize_model_dispatch(self):
        for delta in ({"run_attempt": 2}, {"display_title": "Actions review #629"},
                      {"head_repository": {"full_name": "fork/repo"}}):
            self.api.run = {**review(7), **delta}
            self.api.trusted = [self.api.run]
            with self.subTest(delta=delta), self.assertRaises(actions.Refused):
                self.budget()

    def test_changed_base_between_admission_and_resolution_is_held(self):
        original = self.api.request

        def changed(method, path):
            if "/actions/workflows/" in path:
                self.api.pr["base"]["ref"] = "release"
            return original(method, path)
        self.api.request = changed
        with self.assertRaises(actions.Refused):
            self.resolve()
