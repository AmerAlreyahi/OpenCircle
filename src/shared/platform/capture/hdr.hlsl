// HDR screen frames to the 8-bit picture the user sees (H-01): `hdr::pixel` on the GPU, the
// same formula and the same knee. In: linear scRGB (1.0 = 80 nits). Out: sRGB bytes in
// B, G, R, A order (written swizzled into an RGBA8 texture), as desktop duplication gives them.
Texture2D<float4> src : register(t0);
RWTexture2D<unorm float4> dst : register(u0);
cbuffer White : register(b0)
{
    float scale; // 80 / SDR white nits
    float3 unused;
};

[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint w, h;
    dst.GetDimensions(w, h);
    if (id.x >= w || id.y >= h)
        return;
    float3 c = min(max(src.Load(int3(id.xy, 0)).rgb * scale, 0.0), 1000.0);
    float m = max(c.r, max(c.g, c.b));
    if (m > 1.001)
    {
        float t = 1.0 - 1.0 / m;
        c = lerp(c / m, 1.0, t * t);
    }
    c = saturate(c);
    float3 s = c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055;
    dst[id.xy] = float4(s.bgr, 1.0);
}
