# MSLang для Rust

`mslang` — нативный интерпретатор MSLang 3.5.1. Лексер, парсер и исполнение входят в библиотеку. Для подключения укажи путь к каталогу `rust` в зависимостях своего Cargo-проекта.

```toml
[dependencies]
mslang = { path = "/work_space/Bitrix.DevBx/devbx.mslang/rust" }
```

Разобранный скрипт можно сохранить и многократно выполнять с разными входными данными. Функции приложения получают аргументы MSLang и возвращают `mslang::Result<Value>`.

```rust
use mslang::{MslangError, Result, Value, parse_program};

fn main() -> Result<()> {
    let script = parse_program("return twice(price);")?;

    for price in [15.0, 40.0] {
        let mut ctx = script.create_context();
        ctx.limit_steps = 1_000;
        ctx.set_variable("price", Value::Number(price));
        ctx.register_function("twice", |args| match args {
            [Value::Number(n)] => Ok(Value::Number(n * 2.0)),
            _ => Err(MslangError::new("TypeMismatch", "twice ожидает число")),
        })?;
        assert_eq!(ctx.exec()?, Value::Number(price * 2.0));
    }
    Ok(())
}
```

* `parse_expression` разбирает формулу, `parse_program` — программу, `parse` автоматически выбирает режим. У `ParsedScript` доступны исходник и предупреждения. Контекст исполняет дерево, построенное парсером. Первый вызов `to_ast()` создаёт его публичное JSON-представление, повторные вызовы возвращают ссылку на тот же результат. Копии `ParsedScript` делят оба дерева.
* `Context::set_variable` задаёт входные значения. После выполнения `get_variable` читает глобальные переменные. Для объекта приложения реализуй `HostObject` и передай его в `set_host_object`.
* `set_config` передаёт скалярные настройки через `Env`. Для воспроизводимых запусков контекст принимает `now` (Unix-время в секундах), `random_seed` и настройку `timezone` (смещение в минутах или строка вроде `"+03:00"`).
* `limit_steps`, `limit_time_ms` и `limit_alloc_bytes` ограничивают шаги, время и объём создаваемых данных. Значение 0 отключает соответствующий лимит. Диагностика содержит машинный код, сообщение и доступные координаты в исходнике.

Функцию, которую скрипт вернул хосту, можно вызвать через `ctx.invoke(&function, &args)` в том же контексте. Очередной `exec()` создаёт новое исполнение. Парсер ограничивает глубину вложенности до 128 уровней, интерпретатор — до 96 вложенных вызовов функций. Ограничение на использование стека потока может сработать раньше. При достижении этих пределов возвращается ошибка MSLang.

Числа представлены как IEEE-754 binary64. Известное расхождение PHP и TypeScript для остатка от деления целых за границей точности binary64 отслеживается в [MSL-0020](../tasks/open/MSL-0020-big-int-modulo.md). Rust на этих значениях следует числовой модели спецификации.

## Проверки

Из каталога `rust` запусти `cargo test --locked`. Набор включает основные сценарии, регрессии, лимиты, общие файлы `.msl` и эталонные AST. Тест фаззера повторяет 500 входов с фиксированным seed. Для запуска Rust-тестов достаточно Cargo и зависимостей из Cargo.lock.

При обновлении PHP или TS сверяй снимки с исходными наборами. Для этих команд нужны установленные зависимости соседних реализаций.

```sh
python3 tools/check-mirror.py
node tools/reference-cases.mjs --check
python3 tools/php-cases.py --check
```

Чтобы обновить снимки после изменения эталона, запусти последние две команды без `--check`, затем выполни `node tools/test-groups.mjs` и `cargo test --locked`. Описание языка находится в [спецификации MSLang](../php/MSLang.md).

## Производительность

[Сравнение с TypeScript](BENCHMARKS.md) содержит замеры разбора, полного запуска и выполнения с готовым деревом. Для нового замера из каталога `rust` выполни `node tools/speedtest.mjs > speedtest.json`.

[Сравнение трёх движков](../rust-quickjs/BENCHMARKS.md) включает также TypeScript внутри QuickJS в процессе Rust. Для этого замера передай флаг `--quickjs`.
