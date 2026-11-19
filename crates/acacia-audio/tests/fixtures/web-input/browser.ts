import assert from "node:assert/strict";

export function record(value: unknown): Record<string, unknown> {
  assert(value !== null && typeof value === "object" && !Array.isArray(value));
  return value as Record<string, unknown>;
}

export function number(value: unknown): number {
  assert(typeof value === "number" && Number.isFinite(value));
  return value;
}

export class Browser {
  constructor(private readonly session: string, private readonly args: string[]) {}

  async command(args: string[]): Promise<unknown> {
    const child = Bun.spawn([
      "agent-browser", "--session", this.session, "--json", "--args", ["--use-mock-keychain", "--password-store=basic", ...this.args].join(","), ...args,
    ], { stdout: "pipe", stderr: "pipe" });
    const [output, error, code] = await Promise.all([
      new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
    ]);
    assert.equal(code, 0, `${args.join(" ")}: ${error}\n${output}`);
    const result: unknown = JSON.parse(output);
    if (Array.isArray(result)) {
      for (const entry of result) assert.equal(record(entry).success, true, JSON.stringify(entry));
    } else {
      assert.equal(record(result).success, true, output);
    }
    return result;
  }

  async run(...commands: string[][]): Promise<void> {
    for (const command of commands) await this.command(command);
  }

  async evaluate(expression: string): Promise<unknown> {
    const response = record(await this.command(["eval", expression]));
    return record(response.data).result;
  }

  async read(): Promise<Record<string, unknown>> {
    return record(await this.evaluate("globalThis.audioAcceptance.read()"));
  }

  /// Poll `expression` until it is true.
  async waitFor(expression: string, timeoutMs = 20_000): Promise<void> {
    const deadline = Date.now() + timeoutMs;
    while (!(await this.evaluate(expression))) {
      if (Date.now() >= deadline) {
        assert.fail(`timed out waiting for ${expression}: ${JSON.stringify(await this.read())}`);
      }
      await Bun.sleep(150);
    }
  }

  async pageErrors(): Promise<unknown> {
    return record(record(await this.command(["errors"])).data).errors;
  }

  async close(): Promise<void> {
    await this.command(["close"]).catch(() => undefined);
  }
}
