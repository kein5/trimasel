#pragma once

#include <d3d11.h>
#include <wrl/client.h>

#include <stdexcept>
#include <string>

// The experiment has one device and one fixed-size image. No swap chain.
class Upload {
    Microsoft::WRL::ComPtr<ID3D11Device> device;
    Microsoft::WRL::ComPtr<ID3D11DeviceContext> context;
    Microsoft::WRL::ComPtr<ID3D11Texture2D> texture;
    const UINT pitch;

    static void check(HRESULT hr, const char* operation) {
        if (FAILED(hr)) {
            throw std::runtime_error(std::string(operation) + " HRESULT " + std::to_string(hr));
        }
    }

public:
    Upload(int adapterIndex, UINT width, UINT height) : pitch(width * 4) {
        if (adapterIndex < 0) throw std::runtime_error("No SteamVR adapter");
        Microsoft::WRL::ComPtr<IDXGIFactory> factory;
        check(CreateDXGIFactory(IID_PPV_ARGS(&factory)), "CreateDXGIFactory");
        Microsoft::WRL::ComPtr<IDXGIAdapter> adapter;
        check(factory->EnumAdapters(static_cast<UINT>(adapterIndex), &adapter), "EnumAdapters");
        check(D3D11CreateDevice(adapter.Get(), D3D_DRIVER_TYPE_UNKNOWN, nullptr, 0, nullptr, 0,
                                D3D11_SDK_VERSION, &device, nullptr, &context),
              "D3D11CreateDevice");

        D3D11_TEXTURE2D_DESC desc{};
        desc.Width = width;
        desc.Height = height;
        desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
        desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
        check(device->CreateTexture2D(&desc, nullptr, &texture), "CreateTexture2D");
    }

    ID3D11Texture2D* update(const void* rgba) {
        context->UpdateSubresource(texture.Get(), 0, nullptr, rgba, pitch, 0);
        context->Flush();
        check(device->GetDeviceRemovedReason(), "GetDeviceRemovedReason");
        return texture.Get();
    }
};
