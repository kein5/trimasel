// Windows x64 diagnostic. Build separately from TRIMASEL, run each mode in a new process.
#include "frame.h"
#include "upload.h"
#include <openvr_capi.h>
#include <psapi.h>

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cwchar>
#include <optional>
#include <vector>

namespace {
static_assert(sizeof(void*) == 8, "Use the x64 developer prompt");
constexpr uint32_t width = 1600, height = 800;
constexpr uint32_t bytes = width * height * 4;
enum class Mode { raw, texture, fast, full };

bool shortWait(Mode mode) {
    return mode == Mode::fast || mode == Mode::full;
}

void require(bool ok, const std::string& message) {
    if (!ok) throw std::runtime_error(message);
}

template<typename F>
F load(HMODULE dll, const char* name) {
    FARPROC entry = GetProcAddress(dll, name);
    require(entry != nullptr, name);
    // Resolve only the exported functions used by the pinned OpenVR interfaces.
    F fn;
    static_assert(sizeof(fn) == sizeof(entry));
    std::memcpy(&fn, &entry, sizeof(fn));
    return fn;
}

struct Runtime {
    using Interface = intptr_t(*)(const char*, EVRInitError*);
    Interface getInterface;
    void (*shutdown)();

    explicit Runtime(HMODULE dll)
        : getInterface(load<Interface>(dll, "VR_GetGenericInterface")),
          shutdown(load<void(*)()>(dll, "VR_ShutdownInternal")) {
        auto init = load<intptr_t(*)(EVRInitError*, EVRApplicationType)>(dll, "VR_InitInternal");
        EVRInitError error{};
        init(&error, EVRApplicationType_VRApplication_Overlay);
        require(!error, "VR_InitInternal " + std::to_string(error));
    }

    Runtime(const Runtime&) = delete;
    Runtime& operator=(const Runtime&) = delete;
    ~Runtime() { shutdown(); }

    template<typename Table>
    Table& table(const char* version) {
        EVRInitError error{};
        auto name = std::string("FnTable:") + version;
        auto* ptr = reinterpret_cast<Table*>(getInterface(name.c_str(), &error));
        require(!error && ptr, name + " " + std::to_string(error));
        return *ptr;
    }
};

void sample(const char* stage, unsigned n) {
    PROCESS_MEMORY_COUNTERS memory{};
    DWORD handles{};
    require(GetProcessMemoryInfo(GetCurrentProcess(), &memory, sizeof(memory))
            && GetProcessHandleCount(GetCurrentProcess(), &handles), "Process counters");
    std::printf("%s frame=%u ws=%zu handles=%lu\n", stage, n, memory.WorkingSetSize, handles);
    require(memory.WorkingSetSize < 1280ULL * 1024 * 1024, "Working set limit");
}

void trial(Runtime& runtime, Mode mode, unsigned frames) {
    const bool fast = shortWait(mode);
    auto& system = runtime.table<VR_IVRSystem_FnTable>(IVRSystem_Version);
    auto& overlay = runtime.table<VR_IVROverlay_FnTable>(IVROverlay_Version);
    auto check = [&](EVROverlayError code, const char* call) {
        if (code) {
            const char* name = overlay.GetOverlayErrorNameFromEnum(code);
            throw std::runtime_error(std::string(call) + " " + (name ? name : std::to_string(code)));
        }
    };

    MEMORYSTATUSEX memory{};
    memory.dwLength = sizeof(memory);
    require(GlobalMemoryStatusEx(&memory) && memory.ullAvailPhys >= 5ULL * 1024 * 1024 * 1024,
            "This test needs 5 GiB of available memory for headroom");
    std::vector<uint32_t> pixels(width * height, 0xff302010);
    std::vector<uint32_t> copy(pixels.size());
    char key[80];
    sprintf_s(key, "trimasel.upload.%lu", GetCurrentProcessId());
    char name[] = "TRIMASEL upload check";
    std::optional<Upload> upload;
    if (mode != Mode::raw) {
        int32_t adapter = -1;
        system.GetDXGIOutputInfo(&adapter);
        std::printf("adapter=%d\n", adapter);
        upload.emplace(adapter, width, height);
    }

    VROverlayHandle_t handle{};
    check(overlay.CreateOverlay(key, name, &handle), "CreateOverlay");
    unsigned completed = 0;
    unsigned late = 0;
    const auto readImage = [&]() {
        uint32_t w = 0, h = 0;
        std::fill(copy.begin(), copy.end(), 0);
        check(overlay.GetOverlayImageData(handle, copy.data(), bytes, &w, &h), "GetOverlayImageData");
        require(w == width && h == height, "Unexpected image size");
    };
    const auto verify = [&]() {
        readImage();
        if (copy != pixels) {
            unsigned differences = 0;
            for (size_t i = 0; i < pixels.size(); ++i) {
                if (pixels[i] != copy[i]) ++differences;
            }
            std::printf("mismatch frame=%u expected=%08x first=%08x differingPixels=%u\n",
                        completed, pixels[0], copy[0], differences);
            if (mode == Mode::full) {
                const auto counts = frame::count(copy, completed);
                std::printf("pixels current=%u previous=%u other=%u\n",
                            counts.current, counts.previous, counts.other);
            }
            // Distinguish a late image from a persistent mismatch. Never resubmit it.
            for (unsigned i = 1; i <= 4; ++i) {
                Sleep(16);
                readImage();
                if (copy == pixels) {
                    ++late;
                    std::printf("late frame=%u extraReads=%u\n", completed, i);
                    return;
                }
            }
            throw std::runtime_error("Pixels still differ after four extra reads");
        }
        std::printf("verified frame=%u size=%ux%u first=%08x\n", completed, width, height, copy[0]);
    };
    const auto cleanup = [&]() {
        const auto clear = overlay.ClearOverlayTexture(handle);
        const auto destroy = overlay.DestroyOverlay(handle);
        upload.reset();
        std::printf("cleanup clear=%d destroy=%d\n", clear, destroy);
        return !clear && !destroy;
    };
    try {
        check(overlay.SetOverlayWidthInMeters(handle, 0.62f), "SetOverlayWidthInMeters");
        for (unsigned n = 1; n <= frames; ++n) {
            VREvent_t event{};
            while (system.PollNextEvent(&event, sizeof(event))) {
                if (event.eventType == EVREventType_VREvent_Quit) {
                    system.AcknowledgeQuit_Exiting();
                    throw std::runtime_error("SteamVR quit");
                }
            }

            if (mode == Mode::full) {
                std::fill(pixels.begin(), pixels.end(), frame::color(n));
            } else {
                pixels[0] = (fast ? 0xff000000u : 0xff302000u) | n;
            }
            if (upload) {
                Texture_t image{upload->update(pixels.data()), ETextureType_TextureType_DirectX,
                                EColorSpace_ColorSpace_Gamma};
                check(overlay.SetOverlayTexture(handle, &image), "SetOverlayTexture");
            } else {
                check(overlay.SetOverlayRaw(handle, pixels.data(), width, height, 4), "SetOverlayRaw");
            }
            completed = n;
            if (n == 1) check(overlay.ShowOverlay(handle), "ShowOverlay");
            Sleep(fast ? 12 : 65);
            require(overlay.IsOverlayVisible(handle), "Overlay hidden");
            if (n == 1 || n % 20 == 0 || n == 33 || n == 201 || n == 202) sample("active", n);
            if (n == 1 || n == 33 || n == 201 || n == 202 || n == frames || (fast && n % 100 == 0)) {
                verify();
            }
        }
        check(overlay.HideOverlay(handle), "HideOverlay");
        Sleep(65);
        require(!overlay.IsOverlayVisible(handle), "Hide had no effect");
        check(overlay.ShowOverlay(handle), "ShowOverlay");
        Sleep(65);
        require(overlay.IsOverlayVisible(handle), "Show had no effect");
        verify();
        std::puts("hide and show verified");
    } catch (...) {
        std::printf("interrupted completed=%u\n", completed);
        cleanup();
        throw;
    }
    require(cleanup(), "Overlay cleanup failed");
    Sleep(1000);
    sample("destroyed", completed);
    require(late == 0, "Late readbacks: " + std::to_string(late));
}
} // namespace

int wmain(int argc, wchar_t** argv) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    Mode mode;
    if (argc == 3 && !wcscmp(argv[1], L"raw")) {
        mode = Mode::raw;
    } else if (argc == 3 && !wcscmp(argv[1], L"texture")) {
        mode = Mode::texture;
    } else if (argc == 3 && !wcscmp(argv[1], L"texture-fast")) {
        mode = Mode::fast;
    } else if (argc == 3 && !wcscmp(argv[1], L"texture-full")) {
        mode = Mode::full;
    } else {
        std::fprintf(stderr, "compare.exe raw|texture|texture-fast|texture-full <absolute path to SteamVR openvr_api.dll>\n");
        return 2;
    }
    const unsigned frames = shortWait(mode) ? 1100 : 220;
    auto dll = LoadLibraryExW(argv[2], nullptr,
                              LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dll) {
        std::fprintf(stderr, "LoadLibraryExW failed %lu\n", GetLastError());
        return 2;
    }
    int result = 0;
    try {
        std::printf("mode=%ls requested=%u\n", argv[1], frames);
        sample("before", 0);
        {
            Runtime runtime(dll);
            trial(runtime, mode, frames);
        }
    } catch (const std::exception& e) {
        std::fprintf(stderr, "FAILED %s\n", e.what());
        result = 1;
    }
    FreeLibrary(dll);
    try {
        sample("shutdown", 0);
    } catch (const std::exception& e) {
        std::fprintf(stderr, "FAILED %s\n", e.what());
        return 1;
    }
    if (!result) std::printf("PASS completed=%u\n", frames);
    return result;
}
