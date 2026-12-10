import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import Header from './components/Header';
import App from './App';
import type { AudioOutputState } from './types';

const { setSize } = vi.hoisted(() => ({ setSize: vi.fn() }));
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ setSize }),
  LogicalSize: class {
    constructor(
      public width: number,
      public height: number,
    ) {}
  },
}));
vi.mock('./components/Header', async (importOriginal) => {
  const actual = await importOriginal<typeof import('./components/Header')>();
  return { ...actual, default: vi.fn(actual.default) };
});

let output: AudioOutputState;
let resize: () => void;
const mockInvoke = vi.mocked(invoke);

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible');
  vi.spyOn(window.screen, 'availHeight', 'get').mockReturnValue(700);
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: () => void) {
        resize = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  setSize.mockReset().mockResolvedValue(undefined);
  vi.mocked(Header).mockClear();
  output = {
    selectedDeviceId: 'desk',
    devices: [
      { id: 'desk', name: 'Desk', originalName: 'USB Audio', state: 'enabled', isBuiltIn: false },
    ],
  };
  mockInvoke.mockReset().mockImplementation((command) => {
    switch (command) {
      case 'get_audio_output_devices':
        return Promise.resolve(structuredClone(output));
      case 'fetch_all_state':
        return Promise.resolve({ monitors: [], isDark: false });
      case 'get_monitors':
        return Promise.resolve([]);
      case 'get_preferences':
        return Promise.resolve({
          minBrightness: 10,
          profiles: [],
          monitorConfigs: [],
          showContrast: false,
          nightModeSchedule: {},
          tiling: {},
          wallpaper: {},
        });
      case 'get_about_info':
        return Promise.resolve({ os: 'Linux' });
      case 'get_app_version':
        return Promise.resolve('12.8.0');
      default:
        return Promise.resolve(false);
    }
  });
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** Flushes startup invokes and React updates without advancing debounce timers. */
async function settle() {
  await act(async () => {
    await Promise.resolve();
  });
}

/** Advances the visible-panel cache fallback by one polling interval. */
async function poll() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(5_000);
  });
}

describe('low-risk popup optimizations', () => {
  /** Parent renders must not flush an edit before the 100ms debounce expires. */
  it('keeps settings edits debounced across parent renders and flushes on close', async () => {
    const view = render(<App />);
    await settle();
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    await settle();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Show Contrast Slider' }));
    view.rerender(<App />);
    await settle();
    expect(mockInvoke.mock.calls.filter(([command]) => command === 'save_preferences')).toEqual([]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(mockInvoke).toHaveBeenCalledWith('save_preferences', {
      preferences: expect.objectContaining({ showContrast: true }),
    });
    fireEvent.click(screen.getByRole('checkbox', { name: 'Show Contrast Slider' }));
    fireEvent.click(screen.getByTitle('Close'));
    await settle();
    expect(
      mockInvoke.mock.calls
        .filter(([command]) => command === 'save_preferences')
        .map(([, args]) => args),
    ).toEqual([
      { preferences: expect.objectContaining({ showContrast: true }) },
      { preferences: expect.objectContaining({ showContrast: false }) },
    ]);
  });

  /** Repeated equivalent cache replies do not commit another popup subtree render. */
  it('retains unchanged audio snapshots during visible polling', async () => {
    render(<App />);
    await settle();
    const before = vi.mocked(Header).mock.calls.length;
    await poll();
    await poll();
    expect(vi.mocked(Header).mock.calls.length - before).toBe(0);
    expect(screen.getByText('All Speakers (1) - Desk')).toBeInTheDocument();
  });

  /** Every endpoint field and ordered collection change must still reach the popup. */
  it.each([
    ['id', { id: 'dock' }],
    ['name', { name: 'Renamed' }],
    ['originalName', { originalName: 'Native renamed' }],
    ['state', { state: 'disabled' as const }],
    ['isBuiltIn', { isBuiltIn: true }],
  ])('publishes an audio %s change', async (_, patch) => {
    render(<App />);
    await settle();
    const before = vi.mocked(Header).mock.calls.length;
    output.devices[0] = { ...output.devices[0], ...patch };
    await poll();
    expect(vi.mocked(Header).mock.calls.length - before).toBe(1);
  });

  /** Selection, addition, removal, and ordering are part of snapshot identity. */
  it('publishes selection and device collection changes', async () => {
    render(<App />);
    await settle();
    output.selectedDeviceId = null;
    await poll();
    expect(screen.getByText('All Speakers (1)')).toBeInTheDocument();
    output.devices.push({ ...output.devices[0], id: 'other', name: 'Other' });
    await poll();
    fireEvent.click(screen.getByTitle('Show output speakers'));
    expect(screen.getAllByRole('radio').map((radio) => radio.getAttribute('aria-label'))).toEqual([
      'Select Desk',
      'Select Other',
    ]);
    output.devices.reverse();
    await poll();
    expect(screen.getAllByRole('radio').map((radio) => radio.getAttribute('aria-label'))).toEqual([
      'Select Other',
      'Select Desk',
    ]);
    output.devices = [];
    await poll();
    expect(screen.getByText('No audio outputs found')).toBeInTheDocument();
  });

  /** Equal capped sizes are skipped, while content changes and DPI events still resize. */
  it('skips repeated successful sizes without suppressing DPI refits', async () => {
    const view = render(<App />);
    await settle();
    const app = view.container.querySelector('.app')!;
    let height = 900;
    Object.defineProperty(app, 'scrollHeight', { get: () => height });
    await act(async () => {
      resize();
    });
    height = 1000;
    await act(async () => {
      resize();
    });
    expect(setSize.mock.calls.map(([size]) => size)).toEqual([{ width: 400, height: 700 }]);
    height = 400;
    await act(async () => {
      resize();
    });
    await act(async () => {
      fireEvent(window, new Event('dpi-changed'));
    });
    expect(setSize.mock.calls.map(([size]) => size)).toEqual([
      { width: 400, height: 700 },
      { width: 400, height: 400 },
      { width: 400, height: 400 },
    ]);
    expect(mockInvoke).toHaveBeenCalledWith('reanchor_popup_window');
  });

  /** Out-of-order completions must not make an older size eligible for skipping. */
  it('does not reuse stale sizes while native resizes overlap', async () => {
    const view = render(<App />);
    await settle();
    let height = 300;
    Object.defineProperty(view.container.querySelector('.app')!, 'scrollHeight', {
      get: () => height,
    });
    let finishFirst!: () => void;
    let finishSecond!: () => void;
    setSize
      .mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            finishFirst = resolve;
          }),
      )
      .mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            finishSecond = resolve;
          }),
      );
    await act(async () => {
      resize();
    });
    height = 400;
    await act(async () => {
      resize();
    });
    await act(async () => {
      finishSecond();
    });
    await act(async () => {
      finishFirst();
    });
    await act(async () => {
      resize();
    });
    expect(setSize.mock.calls.map(([size]) => size)).toEqual([
      { width: 400, height: 300 },
      { width: 400, height: 400 },
    ]);
    height = 300;
    await act(async () => {
      resize();
    });
    expect(setSize).toHaveBeenLastCalledWith({ width: 400, height: 300 });
  });

  /** A DPR change requires a native refit even when logical dimensions stay equal. */
  it('refits and reanchors when the device pixel ratio changes', async () => {
    let changed!: () => void;
    const removeEventListener = vi.fn();
    vi.stubGlobal(
      'matchMedia',
      vi.fn().mockReturnValue({
        addEventListener: (_event: string, callback: () => void) => {
          changed = callback;
        },
        removeEventListener,
      }),
    );
    vi.spyOn(window.screen, 'availHeight', 'get').mockReturnValue(0);
    const view = render(<App />);
    await settle();
    Object.defineProperty(view.container.querySelector('.app')!, 'scrollHeight', { value: 300 });
    await act(async () => {
      resize();
    });
    await act(async () => {
      changed();
    });
    expect(setSize.mock.calls.map(([size]) => size)).toEqual([
      { width: 400, height: 300 },
      { width: 400, height: 300 },
    ]);
    expect(mockInvoke).toHaveBeenCalledWith('reanchor_popup_window');
    view.unmount();
    expect(removeEventListener).toHaveBeenCalledWith('change', expect.any(Function));
  });

  /** A failed native resize must not prevent the same size from being retried. */
  it('retries rejected sizes and ignores zero-height content', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const view = render(<App />);
    await settle();
    const app = view.container.querySelector('.app')!;
    Object.defineProperty(app, 'scrollHeight', { configurable: true, value: 0 });
    await act(async () => {
      resize();
    });
    expect(setSize).not.toHaveBeenCalled();
    Object.defineProperty(app, 'scrollHeight', { value: 300 });
    setSize.mockRejectedValueOnce(new Error('resize unavailable'));
    await act(async () => {
      resize();
    });
    await act(async () => {
      resize();
    });
    expect(setSize.mock.calls.map(([size]) => size)).toEqual([
      { width: 400, height: 300 },
      { width: 400, height: 300 },
    ]);
  });
});
