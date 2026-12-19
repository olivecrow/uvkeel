#ifndef UV_TOOLS_H
#define UV_TOOLS_H
#ifdef __cplusplus
extern "C" {
#endif

#include <stddef.h>
#include <stdint.h>
typedef struct UvToken UvToken;
typedef struct {
    int32_t mode;
    int32_t workers;
    double hard_angle_deg;
    double source_width;
    double source_height;
} FfiUnwrapConfig;
typedef struct {
    int32_t chart_count;
    int32_t repaired_triangles;
    double repaired_area;
    double seam_metres;
    double elapsed_ms;
} FfiUnwrapStats;
typedef struct {
    int32_t width;
    int32_t height;
    int32_t padding;
    int32_t workers;
    int32_t seed;
    int32_t max_attempts;
    int32_t rotation;
    int32_t boxes_only;
    double max_seconds;
    double target_percent;
} FfiPackConfig;
typedef struct {
    double rot_cos_scale;
    double rot_sin_scale;
    double offset_x;
    double offset_y;
} FfiPlacement;
typedef struct {
    double scale_px_per_unit;
    double fill_percent;
    double upper_bound_percent;
    double elapsed_ms;
    double first_solution_ms;
    double best_solution_ms;
    int32_t attempts;
    int32_t completed;
    int32_t history_len;
    int32_t stop_reason;
    int32_t upper_bound_reason;
    int32_t limiting_chart;
    int32_t method;
    int32_t workers_used;
} FfiPackStats;
typedef struct {
    double width;
    double height;
    double padding;
    int32_t budget;
    int32_t self_only;
    int32_t check_bounds;
} FfiValidationConfig;
typedef struct {
    int32_t triangle_a;
    int32_t triangle_b;
    int32_t is_overlap;
} FfiConflictPair;
typedef struct {
    int32_t overlaps;
    int32_t padding_violations;
    int32_t collapsed;
    int32_t outside;
    int32_t exact_tests;
    int32_t broad_tests;
    int32_t example_count;
    int32_t incomplete;
    double total_area;
} FfiValidationSummary;

typedef struct {
    uint32_t struct_size;
    uint32_t mapping;
    uint32_t mode;
    uint32_t workers;
    uint32_t width_px;
    uint32_t height_px;
    uint32_t keep_index_seams;
    uint32_t split_materials;
    uint32_t use_input_uv_seams;
    uint32_t fallback;
    uint32_t align_world_up;
    uint32_t align;
    uint32_t normalize_density;
    uint32_t flip_u;
    uint32_t flip_v;
    uint32_t trim_enabled;
    uint32_t trim_axis;
    uint32_t trim_fit;
    uint32_t stack;
    uint32_t active_edge[2];
    uint32_t mesh_count;
    double hard_angle_deg;
    double pixels_per_metre;
    double tile_origin[3];
    double u_axis[3];
    double v_axis[3];
    double axis[3];
    double seam_direction[3];
    double radius;
    double circumference_repeats;
    double scale[2];
    double rotate_deg;
    double trim_rect[4];
    double trim_inset_px;
    double offset_px[2];
    double offset_uv[2];
} FfiMapConfig;
typedef struct {
    uint32_t struct_size;
    uint32_t vertex_count;
    uint32_t index_count;
    uint32_t seam_edge_count;
    const double *positions;
    const uint32_t *indices;
    const double *input_uv;
    const double *dest_uv;
    const uint32_t *slots;
    const uint8_t *selected;
    const uint8_t *seam_mask;
    const uint32_t *seam_edges;
} FfiMapInput;
typedef struct {
    double topology_ms;
    double mapping_ms;
    double edit_ms;
    double audit_ms;
    double elapsed_ms;
    double seam_metres;
    double repaired_area;
    uint32_t charts;
    uint32_t repaired_triangles;
    uint32_t applied_seams;
    uint32_t additional_seams;
    uint32_t recovered_quads;
    uint32_t strip_count;
    uint32_t fallback_triangles;
    uint32_t self_overlaps;
    uint32_t intentional_stacks;
} FfiMapStats;
typedef struct {
    uint32_t struct_size;
    uint32_t uv_capacity;
    uint32_t chart_capacity;
    uint32_t group_capacity;
    double *uvs;
    int32_t *chart_ids;
    uint32_t *groups;
    FfiMapStats *stats;
} FfiMapOutput;

uint32_t uv_tools_version(void);
UvToken *uv_tools_token_create(void);
void uv_tools_token_cancel(UvToken *token);
void uv_tools_token_release(UvToken *token);

int32_t uv_tools_unwrap(const FfiUnwrapConfig *config, size_t corner_count,
    const double *xyzuv, const int32_t *tags, double *out_uv,
    int32_t *out_chart_ids, FfiUnwrapStats *out_stats, const UvToken *token);

int32_t uv_tools_map(const FfiMapConfig *config, const FfiMapInput *input,
    FfiMapOutput *output, const UvToken *token);

int32_t uv_tools_pack(const FfiPackConfig *config, size_t chart_count,
    size_t corner_count, const int32_t *chart_corner_counts, const double *weights,
    const double *xy, FfiPlacement *out_placements, FfiPackStats *out_stats,
    size_t history_capacity, double *out_history, const UvToken *token);

int32_t uv_tools_validate(const FfiValidationConfig *config, size_t triangle_count,
    const double *xy, const int32_t *chart_ids, FfiValidationSummary *out_summary,
    size_t max_examples, FfiConflictPair *out_examples, uint8_t *out_conflicts,
    const UvToken *token);

#ifdef __cplusplus
}
#endif
#endif
