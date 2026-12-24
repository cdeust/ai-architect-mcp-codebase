"""Close the open issues that GitHub links to a pull request that the resolver merged.

The job `close-issues` of .github/workflows/pipeline-post-merge.yml starts it, from main as the resolver is. Of each
issue it says first which pull request resolves it, then closes it. That word is its own receipt: it holds the number of
the pull request, and an attempt after one that was cut closes what is said and still open. So an issue that somebody
else closed, or this job for another pull request, gets no word of this one, and one that was opened again since the
merge stays open, whoever did it. The rule is proved, for any number of attempts (rattle/after_merge, section `closing`).
When GitHub does not answer, the job says so and starts again (ADR-0061, point 8).

Sources:
https://docs.github.com/en/graphql/reference/objects#pullrequest (closingIssuesReferences; `mergedBy` may be null)
https://docs.github.com/en/graphql/reference/objects#issueconnection (`nodes`, and each of them, may be null)
https://docs.github.com/en/rest/issues/issues#update-an-issue (state_reason)
https://docs.github.com/en/rest/issues/comments#create-an-issue-comment
https://docs.github.com/en/rest/issues/comments#list-issue-comments (since)
https://docs.github.com/en/rest/issues/events#list-issue-events
"""

from __future__ import annotations

import os

from ci_decisions import decide
from ci_github import GitHub, Unanswered, data_of

# source: the GraphQL login of the GITHUB_TOKEN actor that the resolver merges as.
RESOLVER = "github-actions"
# source: the same actor as REST names it.
BOT = f"{RESOLVER}[bot]"
# What the job knows its comment by, and what stays true if the job is cut once it is written.
SAYS = "#{}, merged by the resolver, resolves this issue."
WHY = "GitHub closes no issue for a merge made with GITHUB_TOKEN: that is left to the job close-issues."
QUERY = """
query($owner: String!, $name: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      merged
      mergedAt
      mergedBy { login }
      closingIssuesReferences(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes { number state repository { nameWithOwner } }
      }
    }
  }
}
"""


def is_whole(value):
    """Whether nothing that was asked for is null: GraphQL may leave out a part so, without an error."""
    if isinstance(value, dict):
        # An empty page has no last entry, so no cursor.
        return all(name == "endCursor" or is_whole(held) for name, held in value.items())
    return all(map(is_whole, value)) if isinstance(value, list) else value is not None


def pages(api, repository, number):
    """The pull request once per page of the issues that it closes. An answer that is not whole is none."""
    owner, name = repository.split("/")
    after = None
    while True:
        variables = {"owner": owner, "name": name, "number": number, "after": after}
        answer = api.request("POST", "/graphql", {"query": QUERY, "variables": variables})
        data = data_of(answer, f"issues of #{number}")
        pull = ((data or {}).get("repository") or {}).get("pullRequest") or {}
        if pull.get("merged") is False:
            # The resolver names a pull request once GitHub confirmed its merge, so this answer is of before. It gives
            # neither the time nor the merger of one that is not merged.
            raise Unanswered(f"PR #{number} is not merged")
        if not is_whole(data):
            raise Unanswered(f"GitHub gave no whole answer about #{number}")
        yield pull
        page = pull["closingIssuesReferences"]["pageInfo"]
        if not page["hasNextPage"]:
            return
        after = page["endCursor"]


def changed_since(api, path, merged_at):
    """Whether somebody closed the issue since the merge, or opened it again. One that was closed since and is open was
    opened again, though GitHub may not list that yet."""
    events = api.records(f"{path}/events")
    return any(one["event"] in ("closed", "reopened") and one["created_at"] >= merged_at for one in events)


def is_said(api, path, says, merged_at):
    """Whether this job wrote its comment for this pull request."""
    comments = api.records(f"{path}/comments?since={merged_at}")
    # The account of the one who wrote it can be gone.
    return any((one["user"] or {}).get("login") == BOT and one["body"].startswith(says) for one in comments)


def close(api, repository, issue, pull):
    """Say in an issue which pull request resolves it, and close it. `pull`: its number and the time of its merge."""
    number, merged_at = pull
    of, name = issue["repository"]["nameWithOwner"], f"#{issue['number']}"
    if of != repository:
        print(f"{of}{name}: another repository, left alone")
        return
    path, says = f"/repos/{repository}/issues/{issue['number']}", SAYS.format(number)
    step = decide(
        "after_merge",
        "closing",
        is_open=issue["state"] == "OPEN",
        changed_since=lambda: changed_since(api, path, merged_at),
        said=lambda: is_said(api, path, says, merged_at),
    )
    if step == "leave":
        since = f"closed or opened again since the merge of #{number}: left as it is"
        print(f"{name} was {since if issue['state'] == 'OPEN' else 'closed already'}")
        return
    if step == "say_then_close":
        api.request("POST", f"{path}/comments", {"body": f"{says} {WHY}"})
    api.request("PATCH", path, {"state": "closed", "state_reason": "completed"})
    print(f"{name} closed by #{number}")


def main():
    api = GitHub(os.environ.get("GH_TOKEN", ""))
    repository, number = os.environ["GITHUB_REPOSITORY"], int(os.environ["PR_NUMBER"])
    issues = []
    for pull in pages(api, repository, number):
        merger = pull["mergedBy"]["login"]
        if merger != RESOLVER:
            # GitHub closes the issues itself when a person merges.
            print(f"PR #{number} merged by {merger}: GitHub closes its issues")
            return 0
        issues += pull["closingIssuesReferences"]["nodes"]
    # Read whole before the first close: a closed issue would move the pages.
    for issue in issues:
        close(api, repository, issue, (number, pull["mergedAt"]))
    if not issues:
        print(f"PR #{number} names no issue to close")
    return 0
