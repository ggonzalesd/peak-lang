CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
.PHONY: test

cauce: src/cauce.c src/script.h
	gcc $(CFLAGS) $< -o $@
test: cauce
	sh tests/run.sh
