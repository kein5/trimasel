// One request per process. UTF-8 input and output are framed by EOF.
// Only the verified model path goes on the command line.
#include "llama.h"
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#include <filesystem>
#endif

namespace {
int score(const char* path) {
  char prompt[1025];
  const auto size = std::fread(prompt, 1, sizeof(prompt), stdin);
  if (!size || size == sizeof(prompt) || !std::feof(stdin)) return 1;

  // The pinned GGUF calls its GPT-2 pre-tokenizer gpt2-small-japanese-char.
  // Select the equivalent built-in implementation without rewriting the file.
  llama_model_kv_override overrides[2]{};
  overrides[0].tag = LLAMA_KV_OVERRIDE_TYPE_STR;
  std::strcpy(overrides[0].key, "tokenizer.ggml.pre");
  std::strcpy(overrides[0].val_str, "gpt-2");
  auto mp = llama_model_default_params();
  mp.kv_overrides = overrides;
  mp.n_gpu_layers = 0;
  std::unique_ptr<llama_model, decltype(&llama_model_free)> model(
      llama_model_load_from_file(path, mp), llama_model_free);
  if (!model) return 2;
  const auto* vocab = llama_model_get_vocab(model.get());
  llama_token tokens[384];
  const int count = llama_tokenize(vocab, prompt, static_cast<int>(size),
                                   tokens, 384, false, false);
  if (count <= 0) return 3;
  auto cp = llama_context_default_params();
  cp.n_ctx = 512;
  cp.n_batch = 512;
  cp.n_threads = cp.n_threads_batch = 2;
  std::unique_ptr<llama_context, decltype(&llama_free)> ctx(
      llama_init_from_model(model.get(), cp), llama_free);
  if (!ctx) return 4;

  std::unique_ptr<llama_sampler, decltype(&llama_sampler_free)> greedy(
      llama_sampler_init_greedy(), llama_sampler_free);
  auto batch = llama_batch_get_one(tokens, count);
  llama_token output[128];
  for (int i = 0; i < 128; ++i) {
    if (llama_decode(ctx.get(), batch) != 0) return 5;
    output[i] = llama_sampler_sample(greedy.get(), ctx.get(), -1);
    if (llama_vocab_is_eog(vocab, output[i])) {
      char text[512];
      const int bytes = llama_detokenize(vocab, output, i, text, sizeof(text),
                                          false, true);
      if (bytes <= 0) return 6;
      return std::fwrite(text, 1, bytes, stdout) == static_cast<size_t>(bytes) ? 0 : 7;
    }
    batch = llama_batch_get_one(&output[i], 1);
  }
  return 8;  // Never accept a truncated correction.
}
}  // namespace

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) {
  if (argc != 2) return 1;
  _setmode(_fileno(stdin), _O_BINARY);
  _setmode(_fileno(stdout), _O_BINARY);
  const std::string path = std::filesystem::path(argv[1]).u8string();
#else
int main(int argc, char** argv) {
  if (argc != 2) return 1;
  const std::string path = argv[1];
#endif
  llama_backend_init();
  const int result = score(path.c_str());
  llama_backend_free();
  return result;
}
