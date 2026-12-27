# Агент CJAVA

Код Chelauncher подключается при старте JVM через [Java Instrumentation](https://docs.oracle.com/en/java/javase/25/docs/api/java.instrument/java/lang/instrument/package-summary.html). Сборка запускается из корня репозитория. Пользователю лаунчера компилятор не нужен.

## Сборка и тесты

Понадобятся Python 3 и JDK 25. Воспроизводимость байтов проверялась на OpenJDK 25.0.2. Переменная `JAVA_HOME` должна указывать на каталог JDK.

```powershell
$mc = "$env:LOCALAPPDATA\Chelauncher\Chelauncher\data\minecraft"
python mods/vanilla-optimizer/build.py --jdk "$env:JAVA_HOME" --test --check
python mods/vanilla-optimizer/build.py --jdk "$env:JAVA_HOME" --test --check --versions "$mc\versions"
```

Первая команда проверяет тестовые классы, упаковку и запись статистики. Вторая дополнительно проверяет преобразования для известных клиентских JAR, найденных в каталоге установленных версий. Она завершится с ошибкой, если подходящих клиентов нет. Для пересборки JAR уберите `--check`. После изменения исходников или профилей нужно обновить оба файла в `crates/chelauncher-minecraft/optimizer/` и пересобрать лаунчер. Rust встраивает их через `include_bytes!`. Список версий в интерфейсе строится из того же `profiles.txt`.

Сборщик сверяет закреплённые SHA-256 зависимостей с Maven Central. Для автономной сборки передайте `--deps <каталог>` с файлами `asm.jar`, `asm-tree.jar`, `asm-analysis.jar` и `lwjgl-unsafe-agent-2.0.jar`. Для тестов нужен `asm-analysis`. Агент компилируется с `--release 8`. Время ZIP-записей и порядок файлов фиксированы. Другой компилятор или библиотека сжатия могут дать другие байты.

## Как добавить выпуск

Каждая группа в [profiles.txt](profiles.txt) начинается с `game <версия> <основная версия Java> <SHA-1 клиента>`. У следующих строк общие поля `<тип> <внутреннее имя класса> <SHA-256 исходных байтов класса>`. Остальные имена и дескрипторы сверяйте по конкретному файлу игры.

| Тип | Что разрешено |
| --- | --- |
| `frames` | Вход в цикл кадра, поля мира, паузы и фокуса. Для старого варианта с `()V` нужен маркер `legacy`. |
| `enum` | Чтение длины и обход массива констант перечисления без изменения массива или передачи его наружу. |
| `quad` | Повторное использование временных массивов в обработке четырёх вершин для точного класса штатного потребителя. |
| `vertex` | Чтение компонент вершины без промежуточного копирования при известном формате данных. |
| `loop` | Развёртка цикла из четырёх итераций в `putBlockBakedQuad`. |
| `section` | Подсказка индекса для повторно используемого объекта в `getOrRegisterBakedQuad`. |

Указывайте по одному правилу на класс в пределах версии. Записи должны идти без пустых строк и комментариев, с одиночным пробелом между полями. Для других сборок используйте новый профиль после проверки сигнатур. Переносить отпечатки по сходству номера версии нельзя. Неподходящий загрузчик, источник, байты или форма инструкций оставляют исходный класс целым. Для диагностики ищите строки `[Chelauncher] Applied` в локальном журнале игры.

Перед добавлением профиля проверьте его на исходном клиенте, запустите верификацию JVM и сравните выходные данные до и после. Для старых версий в качестве справочников использовались [Legacy Fabric Yarn](https://github.com/Legacy-Fabric/yarn), [MCPConfig](https://github.com/MinecraftForge/MCPConfig), [Fabric Yarn](https://github.com/FabricMC/yarn) и [Intermediary](https://github.com/FabricMC/intermediary). В репозиторий не добавляйте игровые JAR и их декомпиляции.

## Локальные измерения

Сценарии в [bench](bench/) используют установленный клиент и его библиотеки. Они создают временную папку, не открывают миры и завершаются с ошибкой при несовпадении выходных байтов.

```powershell
$data = "$env:LOCALAPPDATA\Chelauncher\Chelauncher\data"
$mc = "$data\minecraft"
$j21 = "$data\java\java21\bin\java.exe"
$j25 = "$data\java\java25\bin\java.exe"
python mods/vanilla-optimizer/bench/benchmark.py 1.21.1 --jdk "$env:JAVA_HOME" --minecraft "$mc" --java "$j21" --verify
python mods/vanilla-optimizer/bench/benchmark.py 1.21.1 --jdk "$env:JAVA_HOME" --minecraft "$mc" --java "$j21" --check-vertices
python mods/vanilla-optimizer/bench/benchmark.py 1.21.1 --jdk "$env:JAVA_HOME" --minecraft "$mc" --java "$j21" --runs 8
python mods/vanilla-optimizer/bench/benchmark.py 26.4.1 --jdk "$env:JAVA_HOME" --minecraft "$mc" --java "$j25" --runs 8
```

`--verify` доступен для всех профилей. Он загружает целевые классы без инициализации в JVM с `-Xverify:all`, сравнивает список выполненных преобразований с профилем и проверяет запись искусственного ряда из 600 кадров. Для этой проверки выбирайте ту же версию Java, что и при запуске игры.

`--check-vertices` работает для профилей `vertex` с 1.15 по 1.21.10. Для каждого выпуска выбирайте совместимую Java. Замеры доступны для 1.21.1, 26.1, 26.1.1, 26.1.2, 26.3, 26.4 и 26.4.1. Опции `--versions`, `--libraries` и `--natives` позволяют указать каталог с парой файлов `<версия>.jar` и `<версия>.json`, дополнительный каталог библиотек и распакованные нативные библиотеки.

Для отдельного теста повторной проверки ресурсов нужен полностью скачанный индекс. Ниже приведён пример для установленной 1.21.1.

```powershell
$env:CHELAUNCHER_TEST_ASSET_INDEX = "$mc\assets\indexes\17.json"
cargo test --locked --release -p chelauncher-minecraft benchmark_installed_asset_validation -- --ignored --nocapture
```

Для проверки передачи статистики между упакованным агентом и реальным процессом лаунчера используйте тот же JDK и, например, Java 21. Тест использует временные каталоги и искусственные кадры. Окно игры не открывается.

```powershell
$env:CHELAUNCHER_TEST_JAVA = $j21
cargo test --locked -p chelauncher-minecraft --test vanilla_frames -- --ignored --nocapture
```

Для проверки интерфейса нужны собранный фронтенд, Edge и Playwright. Здесь зависимость устанавливается отдельно в папку результатов. Команды выполняются из корня проекта.

```powershell
pnpm --dir apps/desktop build
pnpm --dir apps/desktop test
npm install --prefix artifacts/vanilla-ui-tools --no-save --ignore-scripts playwright@1.66.1
$env:NODE_PATH = "$PWD\artifacts\vanilla-ui-tools\node_modules"
node scripts/check-vanilla-ui.cjs
```

Сценарий использует локальные ответы вместо команд Tauri. Скриншоты с примерами статистики в `artifacts/vanilla-ui` содержат тестовые значения.

## Сторонние компоненты

- [ASM](https://asm.ow2.io/) 9.10.1 включён с переименованием пакета для изоляции от библиотек игры. [Текст лицензии](ASM-LICENSE.txt) также помещён внутрь агента.
- [LWJGL Unsafe Agent](https://github.com/HMCL-dev/lwjgl-unsafe-agent) 2.0 от HMCL поставляется отдельным неизменённым JAR. [Лицензия Apache 2.0](LWJGL-AGENT-LICENSE.txt) копируется в хранилище агентов лаунчера при установке.

[Инструкция для игроков и границы измерений](../../docs/vanilla-optimization.md)
