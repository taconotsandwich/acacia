// Drives the pinned Chrome for Testing over the DevTools protocol for the web
// input acceptance cases: node's own WebSocket and fetch, and the browser the
// Rust harness names in ACACIA_CHROME_FOR_TESTING_PATH.
import assert from "node:assert/strict";
import { spawn, execFile, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { watch } from "node:fs/promises";
import { waitFor } from "./wait.js";

const BROWSER_PATIENCE_MS = 30_000;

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
  async waitFor(expression: string, timeoutMs = BROWSER_PATIENCE_MS): Promise<void> {
    let last: unknown;
    try {
      await waitFor("browser condition did not complete", async () => {
        try { last = await this.evaluate(expression); return Boolean(last); }
        catch (error) { last = error; return false; }
      }, timeoutMs);
    } catch {
      assert.fail(`timed out waiting for ${expression}: ${String(last)}; state: ${JSON.stringify(await this.read().catch(error => String(error)))}`);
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
    if (chrome?.pid !== undefined) {
      const deadline = Date.now() + BROWSER_PATIENCE_MS;
      const exited = chrome.exitCode !== null || chrome.signalCode !== null
        ? Promise.resolve()
        : new Promise<void>((resolve, reject) => {
          const timer = setTimeout(() => reject(new Error("Chrome did not exit")), BROWSER_PATIENCE_MS);
          chrome.once("exit", () => { clearTimeout(timer); resolve(); });
        });
      try {
        process.kill(-chrome.pid, "SIGKILL");
      } catch (error) {
        if ((error as { code?: string }).code !== "ESRCH") throw error;
      }
      await exited;
      await this.waitForProcessGroup(chrome.pid, deadline);
    }
    if (this.profile !== undefined) {
      rmSync(this.profile, { recursive: true, force: true });
    }
  }

  private async waitForProcessGroup(group: number, deadline: number): Promise<void> {
    await waitFor("Chrome process group did not exit", async () => {
      const output = await new Promise<string>((resolve, reject) => {
        execFile("ps", ["-A", "-o", "pgid=,stat="],
          { timeout: Math.max(1, deadline - Date.now()) }, (error, stdout) => {
          if (error) reject(error); else resolve(stdout);
        });
      });
      return !output.trim().split("\n").some(line => {
        const [id, state] = line.trim().split(/\s+/);
        // Zombies have exited and cannot keep writing to the profile.
        return Number(id) === group && state !== undefined && !/^[ZX]/.test(state);
      });
    }, Math.max(0, deadline - Date.now()));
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
    const abort = new AbortController();
    const timer = setTimeout(() => abort.abort(), BROWSER_PATIENCE_MS);
    const changes = watch(this.profile ?? "", { signal: abort.signal });
    const exited = new Promise<never>((_, reject) => {
      this.chrome?.once("exit", code => reject(new Error(`Chrome exited with ${code}`)));
      this.chrome?.once("error", reject);
    });
    // The process may exit after the port is ready and this wait has returned.
    void exited.catch(() => undefined);
    let change: ReturnType<typeof changes.next> | undefined;
    try {
      for (;;) {
        change = changes.next();
        if (existsSync(file) && readFileSync(file, "utf8").split("\n").length >= 2)
          return Number(readFileSync(file, "utf8").split("\n")[0]);
        await Promise.race([change, exited]);
      }
    } catch (error) {
      if (abort.signal.aborted) throw new Error("Chrome did not open its debugging port");
      throw error;
    } finally {
      clearTimeout(timer);
      abort.abort();
      await change?.catch(() => undefined);
      await changes.return(undefined);
    }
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
