#!/bin/sh
# Плавность окна на GPUI без окна на экране: на данных макета нажимает задачи, меняет виды и размеры.
#   sh scripts/native-feel.sh
# Норма: кадр не дольше 8 мс в сборке --release, инспектор не исчезал, середина не прыгала.
cd "$(dirname "$0")/.." || exit 1
exec cargo run -q --release --offline -p bdvr-native --example feel
