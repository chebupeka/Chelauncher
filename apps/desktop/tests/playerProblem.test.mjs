import test from "node:test";
import assert from "node:assert/strict";
import { playerProblem } from "../src/playerProblem.ts";

test("actionable Russian warnings stay visible", () => {
  for (const title of [
    "Нет совместимой версии библиотеки",
    "Ник уже занят. Выберите другой профиль.",
    "Для входа нужен мод Fabric API.",
  ])
    assert.deepEqual(playerProblem(title), { title });
});
test("operating system details, paths and network failures remain available on demand", () => {
  for (const [msg, hint] of [
    ["I/O error: failed to write E:\\Games\\mods (os error 112)", /места/],
    ["I/O error: Access is denied. (os error 5)", /доступа/],
    ["I/O error: (os error 32)", /занят/],
    ["I/O error: The system cannot find the file specified (os error 2)", /найти файл/],
    ["HTTP 429 Too Many Requests", /минут/],
    ["error sending request for url (https://example.invalid)", /сеть/],
    ["integrity verification failed for mod.jar: SHA-512 mismatch", /проверку/],
    ["Проверьте сборку. C:\\Games\\data\\latest.log", /^Проверьте сборку\.$/],
    ["Первая ошибка\nВторая ошибка", /^Первая ошибка$/],
  ]) {
    const result = playerProblem(msg);
    assert.match(result.title, hint);
    assert.equal(result.details, msg);
  }
});
test("a room code copied into an error is redacted even in details", () => {
  for (const prefix of ["CT1-", "CT2-"]) {
    const code = prefix + "x".repeat(90);
    assert.ok(!JSON.stringify(playerProblem("Приглашение " + code)).includes(code));
  }
});
