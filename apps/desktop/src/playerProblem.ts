/** Keep the exact diagnostic available on request. Short instructions in Russian
 * (including actions for a particular mod) should stay in the foreground. */
export function playerProblem(input: string): { title: string; details?: string } {
  const clean = input.trim().replace(/CT[12]-[\w-]{30,}/g, "[код скрыт]");
  if (!clean) return { title: "Не удалось выполнить действие. Повторите попытку." };
  function explain(title: string) {
    return { title, details: clean };
  }
  if (
    /os error (112|39)\b|ENOSPC|no space left|not enough space on (?:the )?disk|недостаточно места на диске/i.test(
      clean,
    )
  )
    return explain("На диске мало места. Освободите место и повторите попытку.");
  if (/os error (32|33)\b|sharing violation|file is being used|файл занят другим приложением/i.test(clean))
    return explain("Файл занят. Закройте игру и попробуйте ещё раз.");
  if (/os error 5\b|access (?:is )?denied|permission denied|EACCES/i.test(clean))
    return explain("Нет доступа к файлу. Проверьте права на папку игры.");
  if (/os error (2|3)\b|ENOENT|no such file or directory/i.test(clean))
    return explain("Не удалось найти файл. Проверьте папку игры.");
  if (/^integrity verification failed/i.test(clean))
    return explain("Файл не прошёл проверку. Скачайте его заново из надёжного источника.");
  if (/^.*?\bwas not found:\s/i.test(clean)) return explain("Не удалось найти выбранный элемент. Обновите список.");
  if (/\b429\b.*too many requests|HTTP\s*429/i.test(clean))
    return explain("Слишком много запросов. Попробуйте через несколько минут.");
  if (
    /\b(ENOTFOUND|ECONNRESET|ETIMEDOUT|DNS error|connection refused|failed to fetch|error sending request)\b/i.test(
      clean,
    )
  )
    return explain("Не удалось подключиться. Проверьте сеть и повторите попытку.");
  const message = clean.replace(/^(I\/O error|internal error):\s*/i, "");
  const first = message.split(/\r?\n/)[0].trim();
  const technical =
    /(?:[a-z]:[\\/]|https?:\/\/|\.java:\d+|[a-f0-9]{32,}|os error \d+|\b(?:Exception|panic|error code|HRESULT)\b)/i;
  if (first.length <= 165 && !technical.test(first) && /[А-Яа-яЁё]/.test(first)) {
    if (first === clean) return { title: first };
    return explain(first);
  }
  const short = first.match(/^(.{10,105}?[.!?])\s/)?.[1];
  if (short && !technical.test(short) && /[А-Яа-яЁё]/.test(short)) return explain(short);
  if (/^I\/O error:/i.test(clean)) return explain("Не удалось открыть или сохранить файл. Проверьте папку игры.");
  if (/^(?:network|http)|\bhttps?:\/\//i.test(clean)) return explain("Сервис не отвечает. Попробуйте позже.");
  return explain("Не получилось выполнить действие. Подробности можно открыть ниже.");
}
