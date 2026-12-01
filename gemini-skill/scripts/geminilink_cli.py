#!/usr/bin/env python3
"""Zero-dependency CLI client for GeminiLink (runs inside Gemini Task sandbox)."""

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Any, Dict, Optional

DEFAULT_USER_AGENT = (
    "Mozilla/5.0 (compatible; Google-Agent; "
    "+https://developers.google.com/crawling/docs/crawlers-fetchers/google-agent)"
)


def api_request(
    base_url: str,
    token: str,
    method: str,
    endpoint: str,
    query: Optional[Dict[str, str]] = None,
    payload: Optional[Dict[str, Any]] = None,
    timeout: int = 30,
) -> Dict[str, Any]:
    url = base_url.rstrip("/") + endpoint
    if query:
        filtered = {k: v for k, v in query.items() if v is not None}
        if filtered:
            url += "?" + urllib.parse.urlencode(filtered)

    data = None
    headers = {
        "Accept": "application/json",
        "User-Agent": os.environ.get("GEMINILINK_USER_AGENT", DEFAULT_USER_AGENT),
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"

    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8")
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as e:
        body = e.read().decode("utf-8", errors="replace")
        try:
            err_json = json.loads(body)
        except json.JSONDecodeError:
            err_json = {"error": body}
        err_json["http_status"] = e.code
        print(json.dumps(err_json, ensure_ascii=False, indent=2), file=sys.stderr)
        sys.exit(2 if e.code == 409 else 1)
    except urllib.error.URLError as e:
        print(json.dumps({"error": f"Connection failed: {e.reason}"}, ensure_ascii=False), file=sys.stderr)
        sys.exit(1)


def main() -> None:
    parser = argparse.ArgumentParser(description="GeminiLink CLI client")
    parser.add_argument("--url", default=os.environ.get("GEMINILINK_URL", ""), help="GeminiLink base URL")
    parser.add_argument("--token", default=os.environ.get("GEMINILINK_TOKEN", ""), help="Bearer token")

    sub = parser.add_subparsers(dest="cmd", required=True)

    sub.add_parser("health", help="Check GeminiLink health")
    sub.add_parser("roots", help="List authorized roots")

    p_list = sub.add_parser("list", help="List directory entries")
    p_list.add_argument("--root", default=None)
    p_list.add_argument("--path", default="")

    p_read = sub.add_parser("read", help="Read file content + sha256")
    p_read.add_argument("--root", default=None)
    p_read.add_argument("--path", required=True)

    p_write = sub.add_parser("write", help="Write file atomically with optional sha256 lock")
    p_write.add_argument("--root", default=None)
    p_write.add_argument("--path", required=True)
    p_write.add_argument("--content", default=None)
    p_write.add_argument("--content-file", default=None)
    p_write.add_argument("--expected-sha256", default=None)

    p_patch = sub.add_parser("patch", help="Search-and-replace patch with optional sha256 lock")
    p_patch.add_argument("--root", default=None)
    p_patch.add_argument("--path", required=True)
    p_patch.add_argument("--find", required=True)
    p_patch.add_argument("--replace", required=True)
    p_patch.add_argument("--expected-sha256", default=None)
    p_patch.add_argument("--replace-all", action="store_true")

    p_mkdir = sub.add_parser("mkdir", help="Create directory")
    p_mkdir.add_argument("--root", default=None)
    p_mkdir.add_argument("--path", required=True)

    p_search = sub.add_parser("search", help="Search filenames or file content")
    p_search.add_argument("--root", default=None)
    p_search.add_argument("--path", default="")
    p_search.add_argument("--query", required=True)
    p_search.add_argument("--content", action="store_true")
    p_search.add_argument("--limit", type=int, default=50)

    p_exec = sub.add_parser("exec", help="Submit allowlisted command")
    p_exec.add_argument("--root", default=None)
    p_exec.add_argument("--cwd", default="")
    p_exec.add_argument("--command", required=True)
    p_exec.add_argument("--wait", action="store_true", help="Poll until command finishes")
    p_exec.add_argument("--poll-interval", type=float, default=1.0)

    p_status = sub.add_parser("exec-status", help="Get exec job status")
    p_status.add_argument("job_id")

    p_cancel = sub.add_parser("exec-cancel", help="Cancel running exec job")
    p_cancel.add_argument("job_id")

    p_agent_events = sub.add_parser("agent-events", help="Poll the shared agent event stream")
    p_agent_events.add_argument("--after", default="latest", help="Cursor to poll after, or 'latest' to skip history")
    p_agent_events.add_argument("--limit", type=int, default=100)

    p_agent_reply = sub.add_parser("agent-reply", help="Append an assistant message event")
    p_agent_reply.add_argument("--content", required=True)
    p_agent_reply.add_argument("--id", default=None)
    p_agent_reply.add_argument("--status", default="ok")

    p_agent_operation = sub.add_parser("agent-operation", help="Append an assistant operation event")
    p_agent_operation.add_argument("--action", required=True)
    p_agent_operation.add_argument("--target", required=True)
    p_agent_operation.add_argument("--status", required=True)
    p_agent_operation.add_argument("--summary", default=None)
    p_agent_operation.add_argument("--detail", default=None)
    p_agent_operation.add_argument("--output", default=None)
    p_agent_operation.add_argument("--id", default=None)

    args = parser.parse_args()
    if not args.url:
        print('{"error": "Missing --url or GEMINILINK_URL environment variable"}', file=sys.stderr)
        sys.exit(1)

    if args.cmd == "health":
        res = api_request(args.url, "", "GET", "/health")
    elif args.cmd == "roots":
        res = api_request(args.url, args.token, "GET", "/roots")
    elif args.cmd == "list":
        res = api_request(args.url, args.token, "GET", "/list", query={"root": args.root, "path": args.path})
    elif args.cmd == "read":
        res = api_request(args.url, args.token, "GET", "/read", query={"root": args.root, "path": args.path})
    elif args.cmd == "write":
        if args.content_file is not None:
            with open(args.content_file, "r", encoding="utf-8") as f:
                content = f.read()
        elif args.content is not None:
            content = args.content
        else:
            content = sys.stdin.read()
        body: Dict[str, Any] = {"root": args.root, "path": args.path, "content": content}
        if args.expected_sha256:
            body["expected_sha256"] = args.expected_sha256
        res = api_request(args.url, args.token, "POST", "/write", payload=body)
    elif args.cmd == "patch":
        body = {
            "root": args.root,
            "path": args.path,
            "find": args.find,
            "replace": args.replace,
            "replace_all": args.replace_all,
        }
        if args.expected_sha256:
            body["expected_sha256"] = args.expected_sha256
        res = api_request(args.url, args.token, "POST", "/patch", payload=body)
    elif args.cmd == "mkdir":
        res = api_request(args.url, args.token, "POST", "/mkdir", payload={"root": args.root, "path": args.path})
    elif args.cmd == "search":
        res = api_request(
            args.url,
            args.token,
            "POST",
            "/search",
            payload={
                "root": args.root,
                "path": args.path,
                "query": args.query,
                "content_search": args.content,
                "limit": args.limit,
            },
        )
    elif args.cmd == "exec":
        res = api_request(
            args.url,
            args.token,
            "POST",
            "/exec",
            payload={"root": args.root, "cwd": args.cwd, "command": args.command},
        )
        if args.wait and res.get("job_id"):
            job_id = res["job_id"]
            while res.get("status") == "running":
                time.sleep(args.poll_interval)
                res = api_request(args.url, args.token, "GET", f"/exec/{job_id}")
    elif args.cmd == "exec-status":
        res = api_request(args.url, args.token, "GET", f"/exec/{args.job_id}")
    elif args.cmd == "exec-cancel":
        res = api_request(args.url, args.token, "POST", f"/exec/{args.job_id}/cancel")
    elif args.cmd == "agent-events":
        res = api_request(
            args.url,
            args.token,
            "GET",
            "/api/agent/events",
            query={"after": args.after, "limit": str(args.limit)},
        )
    elif args.cmd == "agent-reply":
        body = {
            "type": "message",
            "role": "assistant",
            "content": args.content,
            "status": args.status,
        }
        if args.id:
            body["id"] = args.id
        res = api_request(args.url, args.token, "POST", "/api/agent/events", payload=body)
    elif args.cmd == "agent-operation":
        operation: Dict[str, Any] = {
            "action": args.action,
            "target": args.target,
            "status": args.status,
        }
        if args.summary is not None:
            operation["summary"] = args.summary
        if args.detail is not None:
            operation["detail"] = args.detail
        if args.output is not None:
            operation["output"] = args.output
        body = {
            "type": "operation",
            "content": f"{args.action} {args.target}",
            "status": args.status,
            "operation": operation,
        }
        if args.id:
            body["id"] = args.id
        res = api_request(args.url, args.token, "POST", "/api/agent/events", payload=body)
    else:
        sys.exit(1)

    print(json.dumps(res, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
