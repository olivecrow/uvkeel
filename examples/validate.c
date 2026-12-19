#include <stdio.h>
#include "uv_tools.h"

int check_triangle(void) {
    if (uv_tools_version() != 0x00010002u) return -1;
    FfiValidationConfig cfg = { 128, 128, 1, 8000000, 0, 1 };
    double xy[] = { 1, 1, 10, 1, 1, 10 };
    int32_t chart = 0;
    FfiValidationSummary result;
    int32_t status = uv_tools_validate(&cfg, 1, xy, &chart, &result, 0, NULL, NULL, NULL);
    if (status != 0) return status;
    return (result.incomplete || result.overlaps || result.padding_violations ||
            result.collapsed || result.outside) ? -2 : 0;
}
int main(void) {
    int result = check_triangle();
    printf("UVKeel ABI 0x%08x, triangle check %d\n", (unsigned)uv_tools_version(), result);
    return result != 0;
}
