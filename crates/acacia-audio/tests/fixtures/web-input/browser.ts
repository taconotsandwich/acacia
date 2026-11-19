// Drives the pinned Chrome for Testing over the DevTools protocol for the web
// input acceptance cases: node's own WebSocket and fetch, and the browser the
// Rust harness names in ACACIA_CHROME_FOR_TESTING_PATH.
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";

const LAUNCH_TIMEOUT_MS = 30_000;

export function record(value: unknown): Record<string, unknown> {
  assert(value !== null && typeof value === "object" && !Array.isArray(value));
  return value as Record<string, unknown>;
}

export function number(value: unknown): number {
  assert(typeof value === "number" && Number.isFinite(value));
  return value;
}

interface Reply {
  id?: number;
  method?: string;
  params?: Record<string, unknown>;
  result?: Record<string, unknown>;
  error?: { message: string };
}

/** One headless browser with a profile of its own and the page it drives. */
export class Browser {
  private readonly session: string;
  private readonly args: string[];
  private started: Promise<void> | undefined;
  private chrome: ChildProcess | undefined;
  private profile: string | undefined;
  private socket: WebSocket | undefined;
  private nextId = 1;
  private readonly pending = new Map<number, (reply: Reply) => void>();
  private readonly listeners = new Set<(reply: Reply) => void>();
  private readonly errors: string[] = [];

  /** `session` names the profile folder; `args` are extra Chrome flags. */
  constructor(session: string, args: string[]) {
    this.session = session;
    this.args = args;
  }

  /** One step as the cases spell it: open, click, wait, eval, errors or close. */
  async command(args: string[]): Promise<unknown> {
    const [name, ...rest] = args;
    switch (name) {
      case "open":
        return this.navigate(rest[0]);
      case "click":
        return this.click(rest[0]);
      case "wait":
        if (rest[0] === "--fn") return this.waitFor(rest[1]);
        return sleep(Number(rest[0]));
      case "eval":
        return this.evaluate(rest[0]);
      case "errors":
        return this.pageErrors();
      case "close":
        return this.close();
      default:
        throw new Error(`unknown browser step ${args.join(" ")}`);
    }
  }

  async run(...commands: string[][]): Promise<void> {
    for (const command of commands) await this.command(command);
  }

  /** The value of `expression`, awaited if it is a promise. An exception throws its text. */
  async evaluate(expression: string): Promise<unknown> {
    const result = await this.send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    const exception = result.exceptionDetails as Record<string, unknown> | undefined;
    if (exception !== undefined) throw new Error(`${expression}: ${exceptionText(exception)}`);
    return record(result.result).value;
  }

  async read(): Promise<Record<string, unknown>> {
    return record(await this.evaluate("globalThis.audioAcceptance.read()"));
  }

  /** Poll `expression` until it is true. A poll that throws counts as not yet. */
  async waitFor(expression: string, timeoutMs = 20_000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      let last: unknown;
      try {
        last = await this.evaluate(expression);
        if (last) return;
      } catch (error) {
        last = error;
      }
      if (Date.now() >= deadline) {
        assert.fail(`timed out waiting for ${expression}: ${String(last)}; state: ${JSON.stringify(await this.read().catch(error => String(error)))}`);
      }
      await sleep(150);
    }
  }

  /** Every exception the page has not caught. */
  async pageErrors(): Promise<string[]> {
    await this.start();
    return [...this.errors];
  }

  /** Stops the browser and its helper processes, then removes its profile. */
  async close(): Promise<void> {
    this.socket?.close();
    const chrome = this.chrome;
    if (chrome?.pid !== undefined && chrome.exitCode === null && chrome.signalCode === null) {
      const exited = new Promise(resolve => chrome.once("exit", resolve));
      // The browser leads a process group of its own, so its helpers go too.
      process.kill(-chrome.pid, "SIGKILL");
      await exited;
    }
    // A helper can still be closing a file in the profile as it exits.
    if (this.profile !== undefined) {
      rmSync(this.profile, { recursive: true, force: true, maxRetries: 20, retryDelay: 50 });
    }
  }

  /** Loads `url` and returns once its document has fired the load event. */
  private async navigate(url: string): Promise<void> {
    await this.start();
    const loaded = this.event("Page.loadEventFired");
    const navigated = await this.send("Page.navigate", { url });
    if (typeof navigated.errorText === "string") throw new Error(`navigating to ${url}: ${navigated.errorText}`);
    await loaded;
  }

  /** Clicks the centre of the first element `selector` matches with real mouse input. */
  private async click(selector: string): Promise<void> {
    const centre = await this.evaluate(`(() => {
      const element = document.querySelector(${JSON.stringify(selector)});
      if (element === null) throw new Error('nothing matches ' + ${JSON.stringify(selector)});
      element.scrollIntoView({ block: 'center', inline: 'center' });
      const rect = element.getBoundingClientRect();
      return [rect.left + rect.width / 2, rect.top + rect.height / 2];
    })()`);
    assert(Array.isArray(centre));
    const [x, y] = centre.map(number);
    for (const type of ["mousePressed", "mouseReleased"]) {
      await this.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
    }
  }

  private start(): Promise<void> {
    this.started ??= this.launch();
    return this.started;
  }

  private async launch(): Promise<void> {
    const executable = process.env.ACACIA_CHROME_FOR_TESTING_PATH;
    if (!executable) throw new Error("ACACIA_CHROME_FOR_TESTING_PATH names no Chrome for Testing");
    this.profile = mkdtempSync(join(tmpdir(), `${this.session}-`));
    this.chrome = spawn(executable, [
      "--headless=new",
      "--no-sandbox",
      "--no-first-run",
      "--no-default-browser-check",
      "--use-mock-keychain",
      "--password-store=basic",
      `--user-data-dir=${this.profile}`,
      "--remote-debugging-port=0",
      ...this.args,
      "about:blank",
    ], { stdio: "ignore", detached: true });
    const port = await this.debuggingPort();
    const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json() as Record<string, unknown>[];
    const page = targets.find(target => target.type === "page");
    assert(page !== undefined, "the browser opened no page");
    const socket = new WebSocket(String(page.webSocketDebuggerUrl));
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", reject, { once: true });
    });
    socket.addEventListener("message", message => this.receive(JSON.parse(String(message.data)) as Reply));
    this.socket = socket;
    await this.call("Runtime.enable", {});
    await this.call("Page.enable", {});
  }

  /** The port Chrome wrote to DevToolsActivePort in its profile once it listened. */
  private async debuggingPort(): Promise<number> {
    const file = join(this.profile ?? "", "DevToolsActivePort");
    const deadline = Date.now() + LAUNCH_TIMEOUT_MS;
    while (!existsSync(file) || readFileSync(file, "utf8").split("\n").length < 2) {
      const exitCode = this.chrome?.exitCode ?? null;
      if (exitCode !== null) throw new Error(`Chrome exited with ${exitCode}`);
      if (Date.now() >= deadline) throw new Error("Chrome did not open its debugging port");
      await sleep(50);
    }
    return Number(readFileSync(file, "utf8").split("\n")[0]);
  }

  private receive(reply: Reply): void {
    if (reply.id !== undefined) {
      this.pending.get(reply.id)?.(reply);
      this.pending.delete(reply.id);
      return;
    }
    if (reply.method === "Runtime.exceptionThrown") {
      this.errors.push(exceptionText(record(reply.params?.exceptionDetails)));
    }
    for (const listener of this.listeners) listener(reply);
  }

  private event(method: string): Promise<void> {
    return new Promise(resolve => {
      const listener = (reply: Reply) => {
        if (reply.method !== method) return;
        this.listeners.delete(listener);
        resolve();
      };
      this.listeners.add(listener);
    });
  }

  private async send(method: string, params: Record<string, unknown>): Promise<Record<string, unknown>> {
    await this.start();
    return this.call(method, params);
  }

  /** `send` for a browser already connected, as `launch` leaves it. */
  private async call(method: string, params: Record<string, unknown>): Promise<Record<string, unknown>> {
    const socket = this.socket;
    assert(socket !== undefined);
    const id = this.nextId++;
    const reply = await new Promise<Reply>(resolve => {
      this.pending.set(id, resolve);
      socket.send(JSON.stringify({ id, method, params }));
    });
    if (reply.error !== undefined) throw new Error(`${method}: ${reply.error.message}`);
    return reply.result ?? {};
  }
}

function exceptionText(details: Record<string, unknown>): string {
  const exception = details.exception as Record<string, unknown> | undefined;
  return String(exception?.description ?? details.text);
}
