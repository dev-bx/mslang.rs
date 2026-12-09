# Rust-реализация MSLang

Публичный API и пример подключения описаны в [README.md](README.md). Поведение языка сверяй со [спецификацией](../php/MSLang.md) и исходными тестами PHP и TypeScript.

Сохраняй исходные имена тестов, тексты скриптов, значения, коды ошибок и позиции. Корпуса `tests/scripts` и `tests/ast` должны побайтово совпадать во всех трёх реализациях. Снимки для Cargo воспроизводятся командами из README.

В каталоге `rust` запускай `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` и `cargo test --locked`. Изменения в языке сверяй через `python3 tools/check-mirror.py`. Версию и ревизию языка бери из эталона PHP.
