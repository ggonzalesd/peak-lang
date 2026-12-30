CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
.PHONY: test

build/cauce: src/cauce.c src/script.h
	mkdir -p build
	gcc $(CFLAGS) $< -o $@
test: build/cauce
	sh tests/run.sh
