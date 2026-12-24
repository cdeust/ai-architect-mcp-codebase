"""Close the open issues GitHub links to a PR the resolver merged.

    GH_TOKEN=... GITHUB_REPOSITORY=owner/name PR_NUMBER=7 ci_close_issues.py

The job `close-issues` of pipeline-post-merge.yml starts it, from the default branch as the resolver is. It loads the
standard library alone.

Sources:
https://docs.github.com/en/graphql/reference/objects#pullrequest (closingIssuesReferences; `mergedBy` may be null)
https://docs.github.com/en/graphql/reference/objects#issueconnection (`nodes`, and each of them, may be null)
https://docs.github.com/en/rest/issues/issues#update-an-issue (state_reason)
https://docs.github.com/en/rest/issues/issues#get-an-issue (closed_at, closed_by)
https://docs.github.com/en/rest/issues/comments#create-an-issue-comment
https://docs.github.com/en/rest/issues/comments#list-issue-comments (since)
"""

import json
import os
import sys
from urllib.request import Request, urlopen

API = "https://api.github.com"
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


def call(method, url, payload=None):
    request = Request(
        url,
        data=None if payload is None else json.dumps(payload).encode(),
        method=method,
        headers={
            "Authorization": f"Bearer {os.environ['GH_TOKEN']}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
        },
    )
    with urlopen(request, timeout=30) as response:
        return json.loads(response.read() or b"null")


def is_whole(value):
    """Whether nothing that was asked for is null: GraphQL may leave out a part so, without an error."""
    if isinstance(value, dict):
        # An empty page has no last entry, so no cursor.
        return all(name == "endCursor" or is_whole(held) for name, held in value.items())
    return all(map(is_whole, value)) if isinstance(value, list) else value is not None


def pages(owner, name, number):
    """The pull request once per page of the issues it closes. An answer that is not whole is none."""
    after = None
    while True:
        variables = {"owner": owner, "name": name, "number": number, "after": after}
        answer = call("POST", f"{API}/graphql", {"query": QUERY, "variables": variables})
        if answer.get("errors") or not is_whole(answer.get("data")):
            raise SystemExit(f"close-issues: GitHub gave no whole answer, errors: {answer.get('errors')}")
        pull = answer["data"]["repository"]["pullRequest"]
        yield pull
        page = pull["closingIssuesReferences"]["pageInfo"]
        if not page["hasNextPage"]:
            return
        after = page["endCursor"]


def said(path, start, since):
    """Whether a comment of this job that starts so was written since that time."""
    page, found = 1, [None]
    while found:
        found = call("GET", f"{path}/comments?since={since}&per_page=100&page={page}")
        # The account of an author can be gone.
        if any((one["user"] or {}).get("login") == BOT and one["body"].startswith(start) for one in found):
            return True
        page += 1
    return False


def unsaid(path):
    """Whether this job closed the issue in an attempt that was cut before its comment."""
    issue = call("GET", path)
    return (issue["closed_by"] or {}).get("login") == BOT and not said(path, SAYS, issue["closed_at"])


def close(issue, number, repository, merged_at):
    owner_repo = issue["repository"]["nameWithOwner"]
    if owner_repo != repository:
        print(f"{owner_repo}#{issue['number']}: another repository, left alone")
        return
    path = f"{API}/repos/{repository}/issues/{issue['number']}"
    if issue["state"] == "OPEN":
        if said(path, f"{SAYS}{number},", merged_at):
            # This job runs again after it did its work, and somebody has opened the issue since.
            print(f"#{issue['number']} was closed by #{number} and opened again: left open")
            return
        # Close first: a failed close must not leave a "Closed by" comment.
        call("PATCH", path, {"state": "closed", "state_reason": "completed"})
    elif not unsaid(path):
        print(f"#{issue['number']} already {issue['state'].lower()}")
        return
    body = f"{SAYS}{number}, merged by the resolver (its GITHUB_TOKEN merge does not trigger GitHub's closing keywords)."
    call("POST", f"{path}/comments", {"body": body})
    print(f"#{issue['number']} closed by #{number}")


def main():
    repository = os.environ["GITHUB_REPOSITORY"]
    owner, name = repository.split("/")
    number = int(os.environ["PR_NUMBER"])
    issues = []
    for pull in pages(owner, name, number):
        if pull["merged"] is not True:
            raise SystemExit(f"close-issues: PR #{number} is not merged")
        merger = pull["mergedBy"]["login"]
        if merger != RESOLVER:
            # GitHub closes the issues itself when a person merges.
            print(f"PR #{number} merged by {merger}: GitHub closes its issues")
            return 0
        issues += pull["closingIssuesReferences"]["nodes"]
    # Read whole before the first close: a closed issue would move the pages.
    for issue in issues:
        close(issue, number, repository, pull["mergedAt"])
    if not issues:
        print(f"PR #{number} names no issue to close")
    return 0


if __name__ == "__main__":
    sys.exit(main())
