
#include <steam/steam_api.h>
#include <new>

extern "C" {
    typedef void (*RustCallbackFn)(void*);
    typedef void (*RustCallResultFn)(
        void*,
        bool,
        SteamAPICall_t
    );
}

class RustCallResult final : public CCallbackBase {
public:
    RustCallResult(
        int size,
        SteamAPICall_t api_call,
        RustCallResultFn fn
    )
        : size_(size), api_call_(api_call), fn_(fn) {
        m_nCallbackFlags = 0;
    }

    void Run(void* param) override {
        fn_(param, false, api_call_);
    }

    void Run(
        void* param,
        bool io_failure,
        SteamAPICall_t api_call
    ) override {
        fn_(param, io_failure, api_call);
    }

    int GetCallbackSizeBytes() override {
        return size_;
    }

private:
    int size_;
    SteamAPICall_t api_call_;
    RustCallResultFn fn_;
};

class RustCallback final : public CCallbackBase {
public:
    RustCallback(int size, bool game_server, RustCallbackFn fn)
        : size_(size), fn_(fn) {
        if (game_server)
            m_nCallbackFlags |= 0x02;
    }

    void Run(void* param) override {
        fn_(param);
    }

    void Run(
        void* param,
        bool io_failure,
        SteamAPICall_t api_call
    ) override {
        fn_(param);
    }

    int GetCallbackSizeBytes() override {
        return size_;
    }

private:
    int size_;
    RustCallbackFn fn_;
};

extern "C" CCallbackBase* rust_callback_create(
    int size,
    bool game_server,
    RustCallbackFn fn
) noexcept {
    if (!fn || size <= 0)
        return nullptr;

    return new (std::nothrow)
        RustCallback(size, game_server, fn);
}

extern "C" void rust_callback_destroy(
    CCallbackBase* callback
) noexcept {
    delete static_cast<RustCallback*>(callback);
}

extern "C" CCallbackBase* rust_call_result_create(
    int size,
    SteamAPICall_t api_call,
    RustCallResultFn fn
) noexcept {
    if (!fn || size <= 0)
        return nullptr;

    return new (std::nothrow)
        RustCallResult(size, api_call, fn);
}

extern "C" void rust_call_result_destroy(
    CCallbackBase* callback
) noexcept {
    delete static_cast<RustCallResult*>(callback);
}
