CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
cauce: cauce.c script.h
	gcc $(CFLAGS) $< -o $@
test: cauce
	sh test.sh
