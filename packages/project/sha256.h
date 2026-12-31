#ifndef CAUCE_SHA256_H
#define CAUCE_SHA256_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
  uint32_t state[8];
  uint64_t length;
  unsigned char block[64];
} Sha256;

void sha256_start(Sha256 *hash);
void sha256_add(Sha256 *hash, const void *data, size_t size);
// Writes 64 hexadecimal digits and a zero.
void sha256_end(Sha256 *hash, char text[65]);

#endif
