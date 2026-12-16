// skills/powerbi-pbip/scripts/desktop-reload.mjs の試験。Desktop Bridge の偽物（JSON-RPC を返すパイプ）を立て、
// 未保存の変更があるか分からないときに読み直さないこと、Desktop を選べないときに止まることを確かめる。
//   node --test test/powerbi-pbip.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { randomUUID } from "node:crypto";
import fs from "node:fs";
import { encodeMessage, decodeMessages, listBridgePids, parseArgs, safeToReload, samePath, isOwned, readOwned, run } from "../skills/powerbi-pbip/scripts/desktop-reload.mjs";

test("見出しの長さは本文のバイト数（日本語を含む）", () => {
    const frame = encodeMessage({ jsonrpc: "2.0", id: "1", result: { path: "月次実績" } });
    const [head, body] = frame.toString("utf8").split("\r\n\r\n");
    assert.equal(head, `Content-Length: ${Buffer.byteLength(body, "utf8")}`);
});

test("分かれて届いたメッセージも、そろってから取り出す", () => {
    const a = encodeMessage({ id: "a", result: 1 });
    const b = encodeMessage({ id: "b", result: { success: true } });
    const all = Buffer.concat([a, b]);
    const first = decodeMessages(all.subarray(0, a.length + 5));
    assert.deepEqual(first.messages, [{ id: "a", result: 1 }]);
    const second = decodeMessages(Buffer.concat([first.rest, all.subarray(a.length + 5)]));
    assert.deepEqual(second.messages, [{ id: "b", result: { success: true } }]);
    assert.equal(second.rest.length, 0);
});

test("Bridge のパイプだけをプロセス ID にする", () => {
    assert.deepEqual(listBridgePids(["pbi-desktop-bridge-33752", "other-pipe", "pbi-desktop-bridge-x", "pbi-desktop-bridge-28140"]), ["33752", "28140"]);
});

test("--pid は数字だけを受け、値が無い・ほかの引数が続くときは誤りにする", () => {
    const base = { pid: undefined, reloadModelDefinition: true, waitSeconds: 0, discardUnsaved: false, mode: "reload" };
    assert.deepEqual(parseArgs(["--pid", "123"]), { ...base, pid: "123" });
    assert.deepEqual(parseArgs(["--report-only"]), { ...base, reloadModelDefinition: false });
    assert.deepEqual(parseArgs(["--discard-unsaved"]), { ...base, discardUnsaved: true });
    assert.deepEqual(parseArgs(["--wait-saved", "30"]), { ...base, waitSeconds: 30, mode: "wait" });
    assert.deepEqual(parseArgs(["--claim", "--pid", "7"]), { ...base, pid: "7", mode: "claim" });
    assert.ok(parseArgs(["--wait-saved"]).error);
    assert.ok(parseArgs(["--wait-saved", "1.5"]).error);
    assert.ok(parseArgs(["--wait-saved", "5", "--report-only"]).error);
    assert.ok(parseArgs(["--claim", "--wait-saved", "5"]).error);
    assert.ok(parseArgs(["--claim", "--release"]).error);
    assert.ok(parseArgs(["--claim", "--discard-unsaved"]).error);
    assert.ok(parseArgs(["--pid"]).error);
    assert.ok(parseArgs(["--pid", "--report-only"]).error);
    assert.ok(parseArgs(["--pid", "12a"]).error);
    assert.ok(parseArgs(["--reload"]).error);
});

test("読み直してよいのは、未保存の変更が無いと分かり、ファイルが分かるときだけ", () => {
    assert.equal(safeToReload({ hasUnsavedChanges: false, currentFilePath: "C:/a.pbip" }), true);
    assert.equal(safeToReload({ hasUnsavedChanges: true, currentFilePath: "C:/a.pbip" }), false);
    assert.equal(safeToReload({ hasUnsavedChanges: null, currentFilePath: "C:/a.pbip" }), false);
    assert.equal(safeToReload({ currentFilePath: "C:/a.pbip" }), false);
    assert.equal(safeToReload({ details: { hasUnsavedChanges: false }, currentFilePath: "C:/a.pbip" }), false);
    assert.equal(safeToReload({ hasUnsavedChanges: false }), false);
    assert.equal(safeToReload(null), false);
});

// Bridge の偽物。state に返す値を決め（配列なら呼ばれるごとに順に返し、最後の値を繰り返す）、受け取ったメソッドと引数を calls に残す。silent なら応答しない
async function fakeBridge({ state, reload = { success: true }, silent = false }) {
    const pipe = process.platform === "win32" ? `\\\\.\\pipe\\powerbi-pbip-test-${randomUUID()}` : path.join(os.tmpdir(), `powerbi-pbip-${randomUUID()}.sock`);
    const calls = [];
    const server = net.createServer(socket => {
        let buffer = Buffer.alloc(0);
        socket.on("data", chunk => {
            const { messages, rest } = decodeMessages(Buffer.concat([buffer, chunk]));
            buffer = rest;
            for (const m of messages) {
                calls.push({ method: m.method, args: m.params.args });
                if (silent) continue;
                const states = Array.isArray(state) ? state : [state];
                const nth = calls.filter(c => c.method === "application.state.get/v1").length - 1;
                const result = m.method === "application.state.get/v1" ? states[Math.min(nth, states.length - 1)] : reload;
                socket.write(encodeMessage({ jsonrpc: "2.0", id: m.id, result }));
            }
        });
    });
    await new Promise(resolve => server.listen(pipe, resolve));
    return { pipe, calls, close: () => new Promise(resolve => server.close(resolve)) };
}

async function runWith(bridge, argv = [], extra = {}) {
    const out = [];
    const code = await run(argv, { listPids: () => ["4242"], pipePath: () => bridge.pipe, log: s => out.push(s), error: s => out.push(s), ...extra });
    return { code, out: out.join("\n") };
}

test("未保存の変更が無ければ、モデルごと読み直す", async () => {
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: false, currentFilePath: "C:/work/売上.pbip" } });
    try {
        const { code } = await runWith(bridge);
        assert.equal(code, 0);
        assert.deepEqual(bridge.calls.map(c => c.method), ["application.state.get/v1", "file.reload/v1"]);
        assert.deepEqual(bridge.calls[1].args, { reloadModelDefinition: true });
    } finally {
        await bridge.close();
    }
});

test("--report-only では reloadModelDefinition を false で送る", async () => {
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: false, currentFilePath: "C:/work/売上.pbip" } });
    try {
        assert.equal((await runWith(bridge, ["--report-only"])).code, 0);
        assert.deepEqual(bridge.calls[1].args, { reloadModelDefinition: false });
    } finally {
        await bridge.close();
    }
});

for (const [name, state] of [
    ["未保存の変更がある", { hasUnsavedChanges: true, currentFilePath: "C:/work/売上.pbip" }],
    ["未保存かが応答に無い", { currentFilePath: "C:/work/売上.pbip" }],
    ["未保存かが null の", { hasUnsavedChanges: null, currentFilePath: "C:/work/売上.pbip" }],
    ["開いているファイルが分からない", { hasUnsavedChanges: false }],
]) {
    test(`${name}ときは、読み直さずに 1 で止まる`, async () => {
        const bridge = await fakeBridge({ state });
        try {
            assert.equal((await runWith(bridge)).code, 1);
            assert.deepEqual(bridge.calls.map(c => c.method), ["application.state.get/v1"]);
        } finally {
            await bridge.close();
        }
    });
}

test("読み直しが success を返さなければ 1", async () => {
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: false, currentFilePath: "C:/a.pbip" }, reload: { success: false } });
    try {
        assert.equal((await runWith(bridge)).code, 1);
    } finally {
        await bridge.close();
    }
});

test("応答が来なければ、時間切れで失敗する（待ち続けない）", async () => {
    const bridge = await fakeBridge({ silent: true });
    try {
        await assert.rejects(runWith(bridge, [], { timeoutMs: 300 }), /応答が無い/);
        assert.deepEqual(bridge.calls.map(c => c.method), ["application.state.get/v1"]);
    } finally {
        await bridge.close();
    }
});

test("Desktop が 0 個・2 個以上なら、つながずに 2 で止まる。--pid の誤りも 2", async () => {
    const never = () => assert.fail("つないではいけない");
    const quiet = { log: () => {}, error: () => {}, pipePath: never };
    assert.equal(await run([], { ...quiet, listPids: () => [] }), 2);
    assert.equal(await run([], { ...quiet, listPids: () => ["1", "2"] }), 2);
    assert.equal(await run(["--pid"], { ...quiet, listPids: () => ["1"] }), 2);
});

test("パスはスラッシュの向きと大文字・小文字を区別せずに比べ、空は合わない", () => {
    assert.equal(samePath("C:\\Work\\売上.pbip", "c:/work/売上.pbip"), true);
    assert.equal(samePath("C:/a.pbip", "C:/b.pbip"), false);
    assert.equal(samePath("", ""), false);
    assert.equal(samePath(undefined, "C:/a.pbip"), false);
});

test("機械用の記録は、pid と開いているファイルの両方が合うときだけ当たる", () => {
    const list = [{ pid: 4242, currentFilePath: "C:/agent/売上.pbip" }];
    assert.equal(isOwned("4242", { currentFilePath: "C:/agent/売上.pbip" }, list), true);
    assert.equal(isOwned("4242", { currentFilePath: "C:/user/売上.pbip" }, list), false);
    assert.equal(isOwned("1", { currentFilePath: "C:/agent/売上.pbip" }, list), false);
});

function tempOwned(list) {
    const file = path.join(os.tmpdir(), `powerbi-pbip-owned-test-${randomUUID()}.json`);
    if (list) fs.writeFileSync(file, JSON.stringify(list));
    return file;
}

test("--claim で記録し、--release で外す。読み直しはしない", async () => {
    const ownedFile = tempOwned();
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: true, currentFilePath: "C:/agent/売上.pbip" } });
    try {
        assert.equal((await runWith(bridge, ["--claim"], { ownedFile })).code, 0);
        assert.deepEqual(readOwned(ownedFile).map(e => [e.pid, e.currentFilePath]), [[4242, "C:/agent/売上.pbip"]]);
        assert.equal((await runWith(bridge, ["--claim"], { ownedFile })).code, 0);
        assert.equal(readOwned(ownedFile).length, 1);
        assert.equal((await runWith(bridge, ["--release"], { ownedFile })).code, 0);
        assert.deepEqual(readOwned(ownedFile), []);
        assert.ok(!bridge.calls.some(c => c.method === "file.reload/v1"));
    } finally {
        await bridge.close();
        fs.rmSync(ownedFile, { force: true });
    }
});

test("開いているファイルが分からない Desktop は記録しない", async () => {
    const ownedFile = tempOwned();
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: false } });
    try {
        assert.equal((await runWith(bridge, ["--claim"], { ownedFile })).code, 1);
        assert.deepEqual(readOwned(ownedFile), []);
    } finally {
        await bridge.close();
        fs.rmSync(ownedFile, { force: true });
    }
});

test("--discard-unsaved は、記録にある Desktop なら未保存の変更があっても読み直す", async () => {
    const ownedFile = tempOwned([{ pid: 4242, currentFilePath: "C:/agent/売上.pbip" }]);
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: true, currentFilePath: "C:/agent/売上.pbip" } });
    try {
        const { code, out } = await runWith(bridge, ["--discard-unsaved"], { ownedFile });
        assert.equal(code, 0);
        assert.deepEqual(bridge.calls.map(c => c.method), ["application.state.get/v1", "file.reload/v1"]);
        assert.match(out, /"discardedUnsaved":true/);
    } finally {
        await bridge.close();
        fs.rmSync(ownedFile, { force: true });
    }
});

for (const [name, list] of [
    ["記録が無い", undefined],
    ["pid は同じでもファイルが違う（pid の使い回し）", [{ pid: 4242, currentFilePath: "C:/agent/売上.pbip" }]],
]) {
    test(`--discard-unsaved でも、${name}人の Desktop の未保存は捨てずに 1 で止まる`, async () => {
        const ownedFile = tempOwned(list);
        const bridge = await fakeBridge({ state: { hasUnsavedChanges: true, currentFilePath: "C:/user/売上.pbip" } });
        try {
            assert.equal((await runWith(bridge, ["--discard-unsaved"], { ownedFile })).code, 1);
            assert.deepEqual(bridge.calls.map(c => c.method), ["application.state.get/v1"]);
        } finally {
            await bridge.close();
            fs.rmSync(ownedFile, { force: true });
        }
    });
}

test("--discard-unsaved でも、未保存かが分からなければ止まる", async () => {
    const ownedFile = tempOwned([{ pid: 4242, currentFilePath: "C:/agent/売上.pbip" }]);
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: null, currentFilePath: "C:/agent/売上.pbip" } });
    try {
        assert.equal((await runWith(bridge, ["--discard-unsaved"], { ownedFile })).code, 1);
        assert.ok(!bridge.calls.some(c => c.method === "file.reload/v1"));
    } finally {
        await bridge.close();
        fs.rmSync(ownedFile, { force: true });
    }
});

test("--wait-saved は保存されるまで待ち、読み直さずに 0 で返る", async () => {
    const saved = { hasUnsavedChanges: false, currentFilePath: "C:/user/売上.pbip" };
    const dirty = { ...saved, hasUnsavedChanges: true };
    const bridge = await fakeBridge({ state: [dirty, dirty, saved] });
    try {
        assert.equal((await runWith(bridge, ["--wait-saved", "5"], { pollMs: 10 })).code, 0);
        assert.deepEqual(bridge.calls.map(c => c.method), ["application.state.get/v1", "application.state.get/v1", "application.state.get/v1"]);
    } finally {
        await bridge.close();
    }
});

test("--wait-saved の時間内に保存されなければ 1。未保存かが分からなくても 1", async () => {
    const bridge = await fakeBridge({ state: { hasUnsavedChanges: true, currentFilePath: "C:/user/売上.pbip" } });
    try {
        const { code, out } = await runWith(bridge, ["--wait-saved", "1"], { pollMs: 100 });
        assert.equal(code, 1);
        assert.match(out, /1 秒待っても保存されなかった/);
        assert.ok(!bridge.calls.some(c => c.method === "file.reload/v1"));
    } finally {
        await bridge.close();
    }
    const unknown = await fakeBridge({ state: { hasUnsavedChanges: null, currentFilePath: "C:/user/売上.pbip" } });
    try {
        assert.equal((await runWith(unknown, ["--wait-saved", "1"], { pollMs: 10 })).code, 1);
    } finally {
        await unknown.close();
    }
});
