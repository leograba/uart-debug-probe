#pragma once
#include "pairing.h"

int server_credentials(const struct profile *p);
int server_open(void);
void server_step(void);
void server_close(void);
