// TRIMASEL's parent job owns the lifetime of the sandboxed child.
#include <windows.h>
#include <cstdio>
#include <string_view>

#include "base/win32/wide_char.h"
#include "base/win32/win_sandbox.h"

int wmain(int argc, wchar_t** argv) {
  const bool background =
      argc == 3 && std::wstring_view(argv[1]) == L"--below-normal";
  if ((!background && argc != 2) ||
      !GetEnvironmentVariableW(L"TRIMASEL_MOZC_PROFILE_DIR", nullptr, 0)) {
    return 2;
  }
  using Sandbox = mozc::WinSandbox;
  Sandbox::SecurityInfo policy;
  policy.integrity_level = Sandbox::INTEGRITY_LEVEL_LOW;
  policy.primary_level = Sandbox::USER_NON_ADMIN;
  policy.impersonation_level = Sandbox::USER_RESTRICTED_SAME_ACCESS;
  policy.in_system_dir = true;
  policy.allow_ui_operation = false;
  policy.use_locked_down_job = true;
  policy.creation_flags = CREATE_NO_WINDOW | CREATE_DEFAULT_ERROR_MODE;
  if (background) policy.creation_flags |= BELOW_NORMAL_PRIORITY_CLASS;

  DWORD pid = 0;
  const auto path = mozc::win32::WideToUtf8(argv[argc - 1]);
  if (!Sandbox::SpawnSandboxedProcess(path, "", policy, &pid) || !pid) {
    return 1;
  }
  std::printf("server_pid=%lu\n", pid);
  return 0;
}
