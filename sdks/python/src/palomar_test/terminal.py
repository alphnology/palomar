"""Line-oriented local customer simulator using the existing bounded control client.

No ANSI screen control, credentials discovery, background thread or server ownership.
Snapshots are retained observations, not a complete chat archive or an SSE journal.
"""

from __future__ import annotations

import argparse
import sys
import time
from typing import Any, Callable, TextIO
from urllib.parse import quote

from . import Client, ControlError

HISTORY_LIMIT = 100


def text(value: Any, limit: int = 512) -> str:
    """Keep server-controlled text from executing terminal escape/control sequences."""
    raw = str(value)
    return "".join(
        char if char.isprintable() else f"\\x{ord(char):02x}" for char in raw[:limit]
    ) + ("…" if len(raw) > limit else "")


class Terminal:
    """A synchronous selected conversation; every mutation revalidates live ownership."""

    def __init__(self, client: Client, output: TextIO = sys.stdout):
        self.client, self.output = client, output
        self.phone: str | None = None
        self.user: str | None = None
        self.waba: str | None = None
        self._last: tuple[Any, ...] | None = None

    def write(self, value: str) -> None:
        print(value, file=self.output, flush=True)

    def state(self) -> dict[str, Any]:
        response = self.client.request("GET", "/_palomar/state")
        data = response.get("data") if isinstance(response, dict) else None
        if (
            not isinstance(data, dict)
            or any(
                not isinstance(data.get(key), dict)
                for key in ("sessions", "phone_numbers")
            )
            or not isinstance(data.get("messages"), list)
        ):
            raise ControlError("Unexpected simulator state shape")
        if any(
            not isinstance(item, dict)
            for key in ("sessions", "phone_numbers")
            for item in data[key].values()
        ):
            raise ControlError("Unexpected simulator resource shape")
        for message in data["messages"]:
            if not isinstance(message, dict) or any(
                not isinstance(message.get(key), str)
                for key in (
                    "id",
                    "phone_number_id",
                    "waba_id",
                    "wa_id",
                    "direction",
                    "status",
                )
            ):
                raise ControlError("Unexpected simulator message shape")
        return data

    def resources(self) -> None:
        data = self.state()
        self.write("Business numbers (phone ID, WABA ID, display name):")
        for identifier, phone in list(data["phone_numbers"].items())[:256]:
            self.write(
                f"  {text(identifier)}  {text(phone.get('waba_id', ''))}  {text(phone.get('verified_name', ''))}"
            )
        self.write("Simulated users (WA ID, name, online):")
        for identifier, user in list(data["sessions"].items())[:256]:
            self.write(
                f"  {text(identifier)}  {text(user.get('name', ''))}  {bool(user.get('online'))}"
            )

    def select(self, phone: str, user: str) -> None:
        data = self.state()
        if phone not in data["phone_numbers"] or user not in data["sessions"]:
            raise ControlError(
                "Choose an existing local business number and simulated user"
            )
        owner = data["phone_numbers"][phone].get("waba_id")
        if not isinstance(owner, str):
            raise ControlError("Unexpected phone ownership shape")
        self.phone, self.user, self.waba, self._last = phone, user, owner, None
        self.refresh()

    def conversation(self) -> tuple[dict[str, Any], list[dict[str, Any]]]:
        if self.phone is None or self.user is None:
            raise ControlError("Select a conversation with /use PHONE_ID WA_ID")
        data = self.state()
        phone, user = data["phone_numbers"].get(self.phone), data["sessions"].get(
            self.user
        )
        if (
            not isinstance(phone, dict)
            or not isinstance(user, dict)
            or phone.get("waba_id") != self.waba
        ):
            self.phone = self.user = self.waba = None
            self._last = None
            raise ControlError(
                "The selected phone, user or owner changed; select a conversation again"
            )
        messages = [
            message
            for message in data["messages"]
            if isinstance(message, dict)
            and message.get("phone_number_id") == self.phone
            and message.get("wa_id") == self.user
            and message.get("waba_id") == phone.get("waba_id")
            and (
                message.get("direction") == "inbound"
                or message.get("status") in ("delivered", "read", "played")
            )
        ]
        return data, messages[-HISTORY_LIMIT:]

    def refresh(self, *, changed_only: bool = False) -> None:
        data, messages = self.conversation()
        signature = (
            self.phone,
            self.user,
            data["sessions"][self.user].get("online"),
            tuple(
                (message.get("id"), message.get("status"), message.get("body"))
                for message in messages
            ),
        )
        if changed_only and signature == self._last:
            return
        self._last = signature
        self.write(
            f"Conversation: {text(self.phone)} / {text(self.user)} ({'online' if data['sessions'][self.user].get('online') else 'offline'})"
        )
        self.write(
            f"Latest {len(messages)} retained messages; display limit {HISTORY_LIMIT}. Older history may have been evicted."
        )
        for message in messages:
            direction = message.get("direction")
            if direction not in ("inbound", "outbound"):
                raise ControlError("Unexpected message direction")
            self.write(
                f"  {'You' if direction == 'inbound' else 'Business'} [{text(message.get('status', ''))}] {text(message.get('id', ''))}: {text(message.get('body', ''))}"
            )

    def send(self, value: str, reply: str | None = None) -> None:
        data, messages = self.conversation()
        if not data["sessions"][self.user].get("online"):
            raise ControlError(
                "The selected user is offline; use /online on before sending"
            )
        if not value.strip() or len(value) > 4096:
            raise ControlError("Message text must contain 1–4096 characters")
        if reply is not None and not any(
            message.get("id") == reply for message in messages
        ):
            raise ControlError(
                "Reply target is not in this conversation's retained display window"
            )
        body: dict[str, Any] = {
            "phone_number_id": self.phone,
            "type": "text",
            "text": {"body": value},
        }
        if reply is not None:
            body["context"] = {"message_id": reply}
        self.client.inbound(self.user, body)
        self.refresh()

    def command(self, line: str) -> bool:
        value = line.rstrip("\r\n")
        if not value.strip():
            return True
        if not value.startswith("/"):
            self.send(value)
            return True
        command, _, arguments = value.partition(" ")
        if command in ("/quit", "/exit"):
            return False
        if command == "/help":
            self.write(
                "/list | /use PHONE_ID WA_ID | /refresh | /watch | /send TEXT | /read | /reply MESSAGE_ID TEXT | /online on|off | /quit"
            )
            self.write(
                "Plain text sends as the selected user. /online changes that user across business numbers. No command resets or stops the server."
            )
        elif command == "/list":
            self.resources()
        elif command == "/use":
            parts = arguments.split()
            if len(parts) != 2:
                raise ControlError("Usage: /use PHONE_ID WA_ID")
            self.select(*parts)
        elif command == "/refresh":
            self.refresh()
        elif command == "/watch":
            self.watch()
        elif command == "/send":
            self.send(arguments)
        elif command == "/reply":
            identifier, separator, body = arguments.partition(" ")
            if not separator:
                raise ControlError("Usage: /reply MESSAGE_ID TEXT")
            self.send(body, identifier)
        elif command == "/read":
            self.conversation()
            self.client.read(self.user, {"phone_number_id": self.phone})
            self.refresh()
        elif command == "/online":
            self.conversation()
            if arguments not in ("on", "off"):
                raise ControlError("Usage: /online on|off")
            self.client.request(
                "PATCH",
                f"/_palomar/sessions/{quote(self.user, safe='')}",
                {"online": arguments == "on"},
            )
            self.refresh()
        else:
            raise ControlError("Unknown command; use /help")
        return True

    def watch(self, sleep: Callable[[float], None] = time.sleep) -> None:
        self.write(
            "Watching retained snapshots. Ctrl-C returns to the prompt; requests are never retried automatically."
        )
        try:
            while True:
                self.refresh(changed_only=True)
                sleep(1)
        except KeyboardInterrupt:
            self.write("Watch stopped.")
        except ControlError:
            self.write(
                "Connection or selection unavailable. Use /refresh to reconnect; no message was retried."
            )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Local customer simulator; attaches to an existing Palomar only"
    )
    parser.add_argument("--base-url", default="http://127.0.0.1:4590")
    parser.add_argument("--phone")
    parser.add_argument("--user")
    parser.add_argument(
        "--once",
        action="store_true",
        help="Print resources or selected retained conversation and exit without writes",
    )
    args = parser.parse_args(argv)
    if bool(args.phone) != bool(args.user):
        parser.error("--phone and --user must be provided together")
    try:
        terminal = Terminal(Client(args.base_url))
        if args.phone:
            terminal.select(args.phone, args.user)
        else:
            terminal.resources()
        if args.once:
            return 0
        terminal.command("/help")
        while True:
            if sys.stdin.isatty():
                print("palomar> ", end="", flush=True)
            line = sys.stdin.readline()
            if not line:
                return 0
            try:
                if not terminal.command(line):
                    return 0
            except ControlError as error:
                terminal.write(f"Error: {text(error)}")
    except KeyboardInterrupt:
        print("\nDisconnected. The server was left running.")
        return 130
    except ControlError as error:
        print(f"Error: {text(error)}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
