// Public release packages only. Never log the signing key or pass it as an argument.
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const pin = path.resolve(__dirname, "../apps/desktop/src-tauri/release-public.hex");
const encrypted = process.env.CHELAUNCHER_SIGNING_FILE;
const published = "Chelauncher-Windows-x64.exe";

function protect(value, operation) {
  const cmd = [
    "$ErrorActionPreference='Stop'",
    "Add-Type -AssemblyName System.Security",
    "$bytes=[Convert]::FromBase64String([Console]::In.ReadToEnd())",
    "$result=[Security.Cryptography.ProtectedData]::" +
      operation +
      "($bytes,$null,[Security.Cryptography.DataProtectionScope]::CurrentUser)",
    "[Console]::Out.Write([Convert]::ToBase64String($result))",
  ].join(";");
  const out = execFileSync(
    path.join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe"),
    ["-NoProfile", "-NonInteractive", "-Command", cmd],
    { input: value.toString("base64"), windowsHide: true, stdio: ["pipe", "pipe", "pipe"] },
  );
  return Buffer.from(out.toString("ascii"), "base64");
}
function pub(key) {
  const jwk = key.export({ format: "jwk" });
  if (jwk.crv !== "Ed25519") throw Error("The release key must use Ed25519.");
  return Buffer.from(jwk.x, "base64url").toString("hex");
}
function init() {
  if (!encrypted || !path.isAbsolute(encrypted) || fs.existsSync(pin) || fs.existsSync(encrypted))
    throw Error("Set a new absolute CHELAUNCHER_SIGNING_FILE path. Existing keys cannot be replaced.");
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const der = privateKey.export({ format: "der", type: "pkcs8" });
  const blob = protect(der, "Protect");
  if (!protect(blob, "Unprotect").equals(der)) throw Error("Unable to verify key protection.");
  fs.mkdirSync(path.dirname(encrypted), { recursive: true });
  fs.writeFileSync(encrypted, blob, { flag: "wx", mode: 0o600 });
  der.fill(0);
  fs.writeFileSync(pin, pub(publicKey) + "\n", { flag: "wx" });
  console.log("Created and checked the Windows user-protected release signing key.");
}
function signingKey() {
  const key = process.env.CHELAUNCHER_SIGNING_KEY
    ? Buffer.from(process.env.CHELAUNCHER_SIGNING_KEY, "base64")
    : protect(fs.readFileSync(encrypted), "Unprotect");
  try {
    const privateKey = crypto.createPrivateKey({ key, format: "der", type: "pkcs8" });
    if (pub(crypto.createPublicKey(privateKey)) !== fs.readFileSync(pin, "utf8").trim())
      throw Error("Wrong release key.");
    return privateKey;
  } finally {
    key.fill(0);
  }
}
function release(file, version, directory) {
  if (process.env.CHELAUNCHER_PUBLIC_BUILD !== "1") throw Error("Only sign credential-free public builds.");
  if (!/^[0-9]+\.[0-9]+\.[0-9]+$/.test(version)) throw Error("A stable version is required.");
  const binary = fs.readFileSync(file);
  if (
    binary.length < 1_048_576 ||
    binary.length > 250 * 1024 * 1024 ||
    binary.subarray(0, 2).toString() !== "MZ" ||
    !binary.includes(Buffer.from("__CHELAUNCHER_CHECK__"))
  )
    throw Error("Choose a public Chelauncher executable with self-check.");
  if (
    !binary.includes(Buffer.from("/*Chelauncher.Build.v1.public@" + version + "*/")) ||
    binary.includes(Buffer.from("/*Chelauncher.Build.v1.local@"))
  ) {
    throw Error("Choose a public executable built for this exact release version.");
  }
  const repository = process.env.CHELAUNCHER_RELEASE_REPOSITORY || "chebupeka/Chelauncher";
  if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repository)) throw Error("Invalid release repository.");
  const bytes = binary.length;
  const sha256 = crypto.createHash("sha256").update(binary).digest("hex");
  const text = Buffer.from(
    ["chelauncher-update-v1", repository, "windows-x86_64", version, bytes, sha256, ""].join("\n"),
  );
  const signature = crypto.sign(null, text, signingKey());
  const raw = Buffer.from(fs.readFileSync(pin, "utf8").trim(), "hex");
  const key = crypto.createPublicKey({
    key: { kty: "OKP", crv: "Ed25519", x: raw.toString("base64url") },
    format: "jwk",
  });
  if (!crypto.verify(null, text, key, signature)) throw Error("Release verification failed.");
  const manifest = { version, bytes, sha256, signature: signature.toString("base64") };
  fs.mkdirSync(directory, { recursive: true });
  fs.writeFileSync(path.join(directory, published), binary);
  fs.writeFileSync(path.join(directory, "Chelauncher-Update.json"), JSON.stringify(manifest, null, 2) + "\n");
  console.log("Signed and verified Chelauncher " + version + ".");
}
try {
  if (process.argv[2] === "init") init();
  else if (process.argv[2] === "release" && process.argv.length === 6) release(...process.argv.slice(3));
  else throw Error("Use init, or release <public.exe> <version> <output>.");
} catch (error) {
  console.error(error.code ? "Cannot read or protect the release signing key." : error.message);
  process.exitCode = 1;
}
