// LLP 1133.024 D3: `acknowledgeShare(id)` inside Hermes.
declare function acknowledgeShare(id: string): Promise<void>;

async function ack(id: unknown): Promise<string> {
  try {
    const out = await acknowledgeShare(id as string);
    return JSON.stringify({ ok: true, value: out === undefined ? "undefined" : String(out) });
  } catch (e: any) {
    return JSON.stringify({
      ok: false,
      name: e?.name ?? "",
      status: e?.status ?? null,
      message: e?.message ?? "",
    });
  }
}

(globalThis as any).exact = {
  abi: 1,
  appId: "test.share_ack",
  grants: "",
  answer(source: string, args: any[]) {
    if (source === "ack") return ack(args[0]);
    if (source === "ackNonString") return ack(42);
    throw new Error("unknown source " + source);
  },
};
