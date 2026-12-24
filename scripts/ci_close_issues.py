"""Close the open issues that GitHub links to a pull request that the resolver merged.

The job `close-issues` of .github/workflows/pipeline-post-merge.yml starts it, from main as the resolver is. When GitHub
does not answer, the job says so and starts again (ADR-0061, point 8): it does the rest then, and nothing twice. An
issue that was opened again since the merge stays open, whoever did it.

Sources:
https://docs.github.com/en/graphql/reference/objects#pullrequest (closingIssuesReferences; `mergedBy` may be null)
https://docs.github.com/en/graphql/reference/objects#issueconnection (`nodes`, and each of them, may be null)
https://docs.github.com/en/rest/issues/issues#update-an-issue (state_reason)
https://docs.github.com/en/rest/issues/issues#get-an-issue (closed_at, closed_by)
https://docs.github.com/en/rest/issues/comments#create-an-issue-comment
https://docs.github.com/en/rest/issues/comments#list-issue-comments (since)
https://docs.github.com/en/rest/issues/events#list-issue-events
"""

from __future__ import annotations

import os

from ci_github import GitHub, Unanswered, data_of

# source: the GraphQL login of the GITHUB_TOKEN actor that the resolver merges as.
RESOLVER = "github-actions"
# source: the same actor as REST names it.
BOT = f"{RESOLVER}[bot]"
SAYS = "Closed by #"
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


def opened_since(api, path, merged_at):
    """Whether an issue that is open was opened again since the merge, whoever did it and whoever had closed it: GitHub
    says so, or that this job closed it since."""
    for one in api.records(f"{path}/events"):
        # The account of the one who did it can be gone.
        by_this_job = (one["actor"] or {}).get("login") == BOT
        opened = one["event"] == "reopened" or (one["event"] == "closed" and by_this_job)
        if opened and one["created_at"] >= merged_at:
            return True
    return False


def unsaid(api, path, merged_at):
    """Whether this job closed the issue since the merge, in an attempt that was cut before its comment."""
    issue = api.request("GET", path)
    if (issue["closed_by"] or {}).get("login") != BOT or issue["closed_at"] < merged_at:
        return False
    comments = api.records(f"{path}/comments?since={issue['closed_at']}")
    return not any((one["user"] or {}).get("login") == BOT and one["body"].startswith(SAYS) for one in comments)


def close(api, repository, issue, pull):
    """Close an issue that the pull request names, and say in it which one it was. `pull`: its number and its time."""
    number, merged_at = pull
    of, name = issue["repository"]["nameWithOwner"], f"#{issue['number']}"
    if of != repository:
        print(f"{of}{name}: another repository, left alone")
        return
    path = f"/repos/{repository}/issues/{issue['number']}"
    if issue["state"] == "OPEN":
        if opened_since(api, path, merged_at):
            print(f"{name} was opened again since the merge of #{number}: left open")
            return
        # Close first: a failed close must not leave a "Closed by" comment.
        api.request("PATCH", path, {"state": "closed", "state_reason": "completed"})
    elif not unsaid(api, path, merged_at):
        print(f"{name} already {issue['state'].lower()}")
        return
    why = "its GITHUB_TOKEN merge does not trigger GitHub's closing keywords"
    api.request("POST", f"{path}/comments", {"body": f"{SAYS}{number}, merged by the resolver ({why})."})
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
