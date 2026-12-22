// GPU vertex updates following nvpro-samples/vk_raytracing_tutorial_KHR, sample 14.
// Always read original indexed glTF data. Absolute revisions must not accumulate drift.
struct Revision {
    float* positions;
    float* normals;
    uint* indices;
    float* dst;
    float* dstNormals;
    uint count;
    uint pad;
    float4 scale;
    float4 shift;
    float4 normalScale;
};
[[vk::push_constant]] ConstantBuffer<Revision> job;

[shader("compute")]
[numthreads(128,1,1)]
void main(uint3 tid : SV_DispatchThreadID) {
    uint i = tid.x;
    if (i >= job.count) return;
    uint j = job.indices[i]*3;
    precise float3 p = float3(job.positions[j], job.positions[j+1], job.positions[j+2]);
    precise float3 n = float3(job.normals[j], job.normals[j+1], job.normals[j+2]);
    // Round products before addition even when the driver contracts FMul+FAdd.
    precise float3 scaled = float3(double3(p) * double3(job.scale.xyz));
    precise float3 v = scaled + job.shift.xyz;
    precise float3 a = n * job.normalScale.xyz;
    precise float3 squares = float3(double3(a)*double3(a));
    precise float len2 = (squares.x+squares.y)+squares.z;
    // Vulkan permits approximate float sqrt/division. Round the two operations
    // individually at the same points as glam's f32 length_recip().
    precise float length32 = float(sqrt(double(len2)));
    precise float recip32 = float(double(1.0) / double(length32));
    precise float3 b = a * recip32;
    uint off = i*3;
    job.dst[off]=v.x; job.dst[off+1]=-v.z; job.dst[off+2]=v.y;
    job.dstNormals[off]=b.x; job.dstNormals[off+1]=-b.z; job.dstNormals[off+2]=b.y;
}
