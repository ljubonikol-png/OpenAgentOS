const fs = require("fs");
const path = require("path");
const { spawnSync } = require("child_process");

const root = path.resolve(__dirname, "..");
const cargo = process.env.CARGO || "cargo";
function run(command, args) {
  const result = spawnSync(command, args, { cwd: root, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(result.stderr || command + " failed");
  return result.stdout;
}
const host = run("rustc", ["-vV"]).split("\n").find(line => line.startsWith("host: ")).slice(6).trim();
const target = process.env.TAURI_ENV_TARGET_TRIPLE || host;
const metadata = JSON.parse(run(cargo, ["metadata", "--no-deps", "--format-version", "1"]));
const args = ["build", "--release", "-p", "openagent-mcp"];
if (target !== host) args.push("--target", target);
run(cargo, args);
const suffix = target.includes("windows") ? ".exe" : "";
const source = path.join(metadata.target_directory, ...(target === host ? [] : [target]), "release", "openagent-mcp" + suffix);
const dir = path.join(root, "apps", "desktop", "src-tauri", "binaries");
fs.mkdirSync(dir, { recursive: true });
const destination = path.join(dir, "openagent-mcp-" + target + suffix);
fs.copyFileSync(source, destination);
console.log("Prepared MCP sidecar: " + destination);
