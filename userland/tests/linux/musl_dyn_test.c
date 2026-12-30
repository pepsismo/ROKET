#include <stdio.h>
#include <stdlib.h>
#include <dlfcn.h>

extern int roket_musl_add(int a, int b);

int main(void) {
    int direct = roket_musl_add(4, 2);
    if (direct != 402) return 1;

    int *heap = (int *)malloc(sizeof(int) * 4);
    if (!heap) return 2;
    heap[0] = direct;
    free(heap);

    void *h = dlopen("/usr/lib/libmusl_demo.so", RTLD_LAZY);
    if (!h) return 3;
    int (*fn)(int, int) = (int (*)(int, int))dlsym(h, "roket_musl_add");
    if (!fn || fn(7, 3) != 703) return 4;
    dlclose(h);

    printf("[TEST:musl-dyn] PASS (ld-musl-x86_64+so+dlopen)\n");
    fflush(stdout);
    return 0;
}
