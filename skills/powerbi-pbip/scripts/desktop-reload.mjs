#!/usr/bin/env node
/**
 * 開いている Power BI Desktop に、PBIP をモデルの定義ごと読み直させる（Desktop Bridge の file.reload/v1）。
 *
 *   node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs [--pid <pid>] [--report-only] [--discard-unsaved]
 *   node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs --wait-saved <秒> [--pid <pid>]
 *   node <この SKILL.md のあるフォルダー>/scripts/desktop-reload.mjs --claim | --release [--pid <pid>]
 *
 * 公式の CLI（@microsoft/powerbi-desktop-bridge-cli 1.0.0・1.1.0）の `powerbi-desktop reload` は reloadModelDefinition に
 * 常に false を渡し（dist/cli.js）、TMDL の変更（メジャーを足すなど）を読み直さない。2026-10-06 に Desktop 2.158.1177.0 で、
 * true で呼ぶと足したメジャーが読まれ、CLI では「フィールドに問題があります」になることを確かめた。
 * データ（cache.abf）はどちらでも読み直さない。M の式の値を変えたら、Desktop のホームの「更新」が要る。
 *
 * 通信は名前付きパイプ \\.\pipe\pbi-desktop-bridge-<pid> の JSON-RPC 2.0（Content-Length の見出しと本文）。
 * 読み直す前に application.state.get/v1 を呼び、未保存の変更が無いと分かったときだけ読み直す（読み直すと、Desktop の中の
 * 未保存の変更が確認なしに捨てられる。2026-10-07 に確かめた）。hasUnsavedChanges が false でない（true・無い・null）とき、
 * currentFilePath が無いときは止める。
 *
 * 未保存の印は 1 つで、人の編集か機械（「更新」・MCP の書き込み）の変更かを見分けられない。そこで Desktop の持ち主で分ける。
 *   --claim    いまの Desktop（pid と開いているファイル）を「機械用」として記録する（エージェントが自分で開いたとき、
 *              ユーザーが「この Desktop は任せる」と言ったとき）。--release で記録から外す。記録は os.tmpdir() の
 *              powerbi-pbip-owned.json。
 *   --discard-unsaved  記録にある Desktop（pid と開いているファイルが両方合う）に限り、未保存の変更があっても捨てて読み直す。
 *              記録に無ければ止める。
 *   --wait-saved <秒>  未保存の変更が無くなる（人が保存する）まで待ち、読み直さずに 0 で返る。人の Desktop で、PBIP を
 *              書く前に使う。書いたあとに保存されると外の変更が消えるので、読み直しの前には待たない。
 *
 * 終了コード：0 読み直した、1 止めた・読み直しに失敗した、2 使い方の誤り・Desktop を選べない
 */
import fs from "node:fs";
import net from "node:net";
import { randomUUID } from "node:crypto";
import { pathToFileURL } from "node:url";
import os from "node:os";
import path from "node:path";

const PIPE_DIR = "\\\\.\\pipe\\";
const PIPE_PREFIX = "pbi-desktop-bridge-";
const TIMEOUT_MS = 60_000; // reload は 7 秒ほどで返った（2026-10-06）
const POLL_MS = 2_000;
export const OWNED_FILE = path.join(os.tmpdir(), "powerbi-pbip-owned.json");

/** JSON-RPC のメッセージを Content-Length の見出しつきで書く */
export function encodeMessage(message) {
    const body = Buffer.from(JSON.stringify(message), "utf8");
    return Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii"), body]);
}

/** 受け取ったバイト列から、そろったメッセージを取り出す。残りは rest で返す */
export function decodeMessages(buffer) {
    const messages = [];
    let rest = buffer;
    for (;;) {
        const end = rest.indexOf("\r\n\r\n");
        if (end < 0) break;
        const match = /Content-Length:\s*(\d+)/i.exec(rest.subarray(0, end).toString("ascii"));
        if (!match) throw new Error("Content-Length の無い見出しを受け取った");
        const length = Number(match[1]);
        if (rest.length < end + 4 + length) break;
        messages.push(JSON.parse(rest.subarray(end + 4, end + 4 + length).toString("utf8")));
        rest = rest.subarray(end + 4 + length);
    }
    return { messages, rest };
}

/** 開いている Desktop の Bridge のプロセス ID */
export function listBridgePids(entries = fs.readdirSync(PIPE_DIR)) {
    return entries.filter(name => name.startsWith(PIPE_PREFIX)).map(name => name.slice(PIPE_PREFIX.length)).filter(pid => /^\d+$/.test(pid));
}

/** 引数を読む。誤りは error に入れる */
export function parseArgs(argv) {
    const args = { pid: undefined, reloadModelDefinition: true, waitSeconds: 0, discardUnsaved: false, mode: "reload" };
    const setMode = mode => {
        if (args.mode !== "reload") return false;
        args.mode = mode;
        return true;
    };
    for (let i = 0; i < argv.length; i++) {
        if (argv[i] === "--report-only") args.reloadModelDefinition = false;
        else if (argv[i] === "--discard-unsaved") args.discardUnsaved = true;
        else if (argv[i] === "--claim" || argv[i] === "--release") {
            if (!setMode(argv[i].slice(2))) return { error: "--claim・--release・--wait-saved は 1 つだけ使う" };
        } else if (argv[i] === "--pid") {
            const value = argv[++i];
            if (!value || !/^\d+$/.test(value)) return { error: "--pid にはプロセス ID（数字）を渡す" };
            args.pid = value;
        } else if (argv[i] === "--wait-saved") {
            const value = argv[++i];
            if (!value || !/^\d+$/.test(value)) return { error: "--wait-saved には待つ秒数（数字）を渡す" };
            if (!setMode("wait")) return { error: "--claim・--release・--wait-saved は 1 つだけ使う" };
            args.waitSeconds = Number(value);
        } else return { error: `知らない引数：${argv[i]}` };
    }
    if (args.mode !== "reload" && (args.discardUnsaved || !args.reloadModelDefinition)) return { error: "--claim・--release・--wait-saved は --pid のほかの引数と一緒に使わない" };
    return args;
}

/** パスを比べられる形にする（Windows は大文字と小文字を区別しない、区切りをそろえる） */
export function samePath(a, b) {
    const norm = p => String(p).replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
    return typeof a === "string" && typeof b === "string" && a !== "" && norm(a) === norm(b);
}

/** 機械用として記録した Desktop の一覧 */
export function readOwned(file = OWNED_FILE) {
    try {
        const list = JSON.parse(fs.readFileSync(file, "utf8"));
        return Array.isArray(list) ? list : [];
    } catch {
        return [];
    }
}

function writeOwned(list, file = OWNED_FILE) {
    fs.writeFileSync(file, JSON.stringify(list, null, 2));
}

/** 記録にあるか。pid と開いているファイルの両方が合うときだけ（pid の使い回しで人の Desktop を取り違えない） */
export function isOwned(pid, state, list) {
    return list.some(e => String(e.pid) === String(pid) && samePath(e.currentFilePath, state?.currentFilePath));
}

/** 読み直してよいか。未保存の変更が無いと分かり、開いているファイルが分かるときだけ true */
export function safeToReload(state) {
    return state?.hasUnsavedChanges === false && typeof state?.currentFilePath === "string" && state.currentFilePath !== "";
}

function connect(path) {
    return new Promise((resolve, reject) => {
        const socket = net.connect(path);
        socket.once("connect", () => {
            socket.off("error", reject);
            resolve(socket);
        });
        socket.once("error", reject);
    });
}

function request(socket, method, args, timeoutMs) {
    const id = randomUUID();
    return new Promise((resolve, reject) => {
        let buffer = Buffer.alloc(0);
        const done = (fn, value) => {
            clearTimeout(timer);
            socket.off("data", onData);
            socket.off("close", onClose);
            socket.off("error", onError);
            fn(value);
        };
        const onData = chunk => {
            buffer = Buffer.concat([buffer, chunk]);
            let decoded;
            try {
                decoded = decodeMessages(buffer);
            } catch (error) {
                return done(reject, error);
            }
            buffer = decoded.rest;
            const reply = decoded.messages.find(m => m.id === id);
            if (!reply) return;
            if (reply.error) done(reject, new Error(`${method}: ${reply.error.message} (${reply.error.code})`));
            else done(resolve, reply.result);
        };
        const onClose = () => done(reject, new Error(`${method}: 応答の前にパイプが閉じた`));
        const onError = error => done(reject, error);
        const timer = setTimeout(() => done(reject, new Error(`${method}: ${timeoutMs / 1000} 秒待っても応答が無い`)), timeoutMs);
        socket.on("data", onData);
        socket.on("close", onClose);
        socket.on("error", onError);
        socket.write(encodeMessage({ jsonrpc: "2.0", id, method, params: { client: "powerbi-pbip", clientActivityId: randomUUID(), args } }));
    });
}

/**
 * 本体。試験では options で、Desktop の一覧（listPids）・つなぐ先（pipePath）・出力（log・error）・時間切れを差し替える
 * @returns {Promise<number>} 終了コード
 */
export async function run(argv, options = {}) {
    const { listPids = listBridgePids, pipePath = pid => PIPE_DIR + PIPE_PREFIX + pid, log = console.log, error = console.error, timeoutMs = TIMEOUT_MS, ownedFile = OWNED_FILE, pollMs = POLL_MS } = options;
    const args = parseArgs(argv);
    if (args.error) {
        error(args.error);
        return 2;
    }
    let pid = args.pid;
    if (!pid) {
        const pids = listPids();
        if (pids.length !== 1) {
            error(pids.length ? `Desktop が ${pids.length} 個開いている（${pids.join(", ")}）。--pid で選ぶ` : "Desktop Bridge につながる Desktop が無い");
            return 2;
        }
        pid = pids[0];
    }
    const socket = await connect(pipePath(pid));
    try {
        let state = await request(socket, "application.state.get/v1", {}, timeoutMs);
        if (args.mode === "wait") {
            const deadline = Date.now() + args.waitSeconds * 1000;
            while (state?.hasUnsavedChanges === true && Date.now() < deadline) {
                await new Promise(resolve => setTimeout(resolve, pollMs));
                state = await request(socket, "application.state.get/v1", {}, timeoutMs);
            }
            if (safeToReload(state)) {
                log(JSON.stringify({ pid: Number(pid), currentFilePath: state.currentFilePath, saved: true }));
                return 0;
            }
            error(state?.hasUnsavedChanges === true
                ? `${args.waitSeconds} 秒待っても保存されなかった（${state.currentFilePath}）`
                : `未保存の変更が無いと確かめられない（応答：${JSON.stringify(state)}）`);
            return 1;
        }
        if (args.mode !== "reload") {
            if (typeof state?.currentFilePath !== "string" || state.currentFilePath === "") {
                error(`開いているファイルが分からない（応答：${JSON.stringify(state)}）。記録しない`);
                return 1;
            }
            const rest = readOwned(ownedFile).filter(e => String(e.pid) !== String(pid));
            writeOwned(args.mode === "claim" ? [...rest, { pid: Number(pid), currentFilePath: state.currentFilePath, claimedAt: new Date().toISOString() }] : rest, ownedFile);
            log(JSON.stringify({ [args.mode === "claim" ? "claimed" : "released"]: { pid: Number(pid), currentFilePath: state.currentFilePath } }));
            return 0;
        }
        const discard = args.discardUnsaved && state?.hasUnsavedChanges === true && isOwned(pid, state, readOwned(ownedFile));
        if (args.discardUnsaved && state?.hasUnsavedChanges === true && !discard) {
            error(`機械用として記録していない Desktop（pid ${pid}、${state.currentFilePath}）の未保存の変更は捨てない。保存してもらうか、--claim の記録を見直す`);
            return 1;
        }
        if (!discard && !safeToReload(state)) {
            error(state?.hasUnsavedChanges === true
                ? `未保存の変更がある（${state.currentFilePath}）。PBIP を書いたあとなら保存させずに止まる。書く前なら --wait-saved で保存を待つ`
                : `未保存の変更が無いと確かめられない（応答：${JSON.stringify(state)}）。読み直さずに止める`);
            return 1;
        }
        const result = await request(socket, "file.reload/v1", { reloadModelDefinition: args.reloadModelDefinition }, timeoutMs);
        log(JSON.stringify({ pid: Number(pid), currentFilePath: state.currentFilePath, reloadModelDefinition: args.reloadModelDefinition, discardedUnsaved: discard, result }));
        return result?.success ? 0 : 1;
    } finally {
        socket.end();
    }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    run(process.argv.slice(2)).then(code => process.exit(code), err => {
        console.error(err.message);
        process.exit(1);
    });
}
