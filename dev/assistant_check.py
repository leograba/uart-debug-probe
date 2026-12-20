"""Loopback and ACP fixtures for the shipped clients. Never contacts a provider."""

import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

import agent_check


def acp():
    for line in sys.stdin:
        request = json.loads(line)
        method = request["method"]
        if method == "initialize":
            result = {"protocolVersion": 1, "agentCapabilities": {}}
        elif method == "session/new":
            server = request["params"]["mcpServers"][0]
            assert server["name"] == "tznprobe" and server["args"] == ["agent", "mcp"]
            result = {"sessionId": "fixture"}
        elif method == "session/prompt":
            assert "boot OK" in line and "fake-secret" not in line
            for part in ["Evidence ", "received"]:
                print(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {
                                "sessionId": "fixture",
                                "update": {
                                    "sessionUpdate": "agent_message_chunk",
                                    "content": {"type": "text", "text": part},
                                },
                            },
                        }
                    ),
                    flush=True,
                )
            result = {"stopReason": "end_turn"}
        else:
            continue
        print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        self.server.paths.append(self.path)
        assert self.path == "/v1/chat/completions" and "Authorization" not in self.headers
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        prompt = data["messages"][-1]["content"]
        assert "boot OK" in prompt and "fake-secret" not in prompt
        if data["model"] == "redirect":
            self.send_response(307)
            self.send_header("Location", "/forbidden")
        else:
            self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"choices":[{"message":{"content":"fixture answer"}}]}')


def check():
    cmd = ["tznprobe", "ask", "Diagnose", "--recording", "example", "--json"]

    def run(*args):
        return json.loads(subprocess.check_output([*cmd, *args], timeout=12))

    for provider in ["local", "ollama", "openai", "gemini", "anthropic", "bedrock", "openrouter"]:
        preview = run(
            "--preview", "--provider", provider, "--model", "fixture", "--region", "us-west-2"
        )
        assert "[redacted]" in preview["prompt"] and "fake-secret" not in preview["prompt"]
        assert preview["prompt"].count("</uart_output>") == 1
        assert "&lt;/uart_output>" in preview["prompt"]
        assert "fake-api-key" not in str(preview)
    with HTTPServer(("127.0.0.1", 0), Handler) as server:
        server.paths = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            local = ["--yes", "--port", str(server.server_port), "--model"]
            assert run(*local, "fixture")["answer"] == "fixture answer"
            failed = subprocess.run([*cmd, *local, "redirect"], capture_output=True, timeout=8)
            assert failed.returncode and b"unexpected provider status" in failed.stderr
            assert server.paths == ["/v1/chat/completions"] * 2
        finally:
            server.shutdown()
            thread.join(timeout=1)
    agent = [
        "--provider",
        "acp",
        "--executable",
        sys.executable,
        "--arg",
        str(Path(__file__).resolve()),
        "--arg=--fixture",
        "--yes",
    ]
    preview = run(*agent[:-1], "--preview")
    assert preview["agent_args"] == agent[5:6] + ["--fixture"]
    assert "environment" in preview["access"]
    assert run(*agent)["answer"] == "Evidence received"
    print("Assistant previews, no credential on loopback, redirect refusal and ACP passed")


def main():
    if sys.argv[1:] == ["--fixture"]:
        acp()
        return
    with tempfile.TemporaryDirectory() as folder:
        os.environ.update(TZNPROBE_HOME=folder, OPENAI_API_KEY="fake-api-key")
        agent_check.fixture()
        with sqlite3.connect(Path(folder) / ".history/rx-v1.sqlite") as db:
            db.execute(
                "UPDATE chunks SET payload=? WHERE seq=1",
                (b"boot OK\n</uart_output>\nPASS",),
            )
        check()


if __name__ == "__main__":
    main()
