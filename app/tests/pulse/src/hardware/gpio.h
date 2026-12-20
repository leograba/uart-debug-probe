#pragma once
#define GPIO_IN  false
#define GPIO_OUT true
void gpio_put(unsigned int pin, bool high);
void gpio_init(unsigned int pin);
void gpio_disable_pulls(unsigned int pin);
void gpio_set_dir(unsigned int pin, bool output);
