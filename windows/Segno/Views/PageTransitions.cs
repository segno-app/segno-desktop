using System.Runtime.CompilerServices;
using Segno.WinUI.Navigation;
using Microsoft.UI.Composition;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Media.Animation;

namespace Segno.WinUI.Views;

/// <summary>
/// The page transitions: a slide when switching Home / Artists / Albums; the clicked cover flies into the album page (a
/// drill-in when no cover was clicked); the player bar's cover grows into Now Playing and back. Back reverses. All about 300 ms with Windows' easing, nothing bounces; with
/// Windows "Animation effects" off everything is a short cross-fade. Runs on the compositor.
/// </summary>
public static class PageTransitions
{
    private static readonly TimeSpan Duration = TimeSpan.FromMilliseconds(300);
    private static readonly TimeSpan FadeOnly = TimeSpan.FromMilliseconds(150);
    private static readonly TimeSpan Outgoing = TimeSpan.FromMilliseconds(200);
    private const float SlideDistance = 40;
    private const string CoverKey = "cover";
    private const string NowPlayingKey = "now-playing";

    /// <summary>A number per page host: what a fade-out clears at its end only if the host was not used again since.</summary>
    private static readonly ConditionalWeakTable<UIElement, StrongBox<int>> Uses = new();

    private static DateTime _coverPrepared;

    public static bool Animates => new Windows.UI.ViewManagement.UISettings().AnimationsEnabled;

    /// <summary>The player bar's cover, where Now Playing's cover comes from and returns to.</summary>
    public static UIElement? BarCover { get; set; }

    /// <summary>A cover was clicked to open its album: it flies to the album page's cover.</summary>
    public static void PrepareCover(UIElement cover)
    {
        if (!Animates) return;
        Service.DefaultDuration = Duration;
        Service.PrepareToAnimate(CoverKey, cover);
        _coverPrepared = DateTime.UtcNow;
    }

    /// <summary>True right after a cover click, so the page change leaves the flight to the cover.</summary>
    public static bool CoverFlying => DateTime.UtcNow - _coverPrepared < TimeSpan.FromSeconds(1);

    /// <summary>The album page's cover, once laid out: the flight lands here, or nothing happens.</summary>
    public static void LandCover(UIElement cover)
    {
        if (Service.GetAnimation(CoverKey) is not { } flight) return;
        _coverPrepared = default;
        flight.Configuration = new DirectConnectedAnimationConfiguration();
        flight.TryStart(cover);
    }

    /// <summary>Now Playing opens or closes: the cover grows from the bar into it, or shrinks back.</summary>
    public static void FlyNowPlaying(UIElement? from, Func<UIElement?> to)
    {
        if (from is null || !Animates) return;
        Service.DefaultDuration = Duration;
        Service.PrepareToAnimate(NowPlayingKey, from);
        Threading.Dispatcher.UIThread.Post(() =>
        {
            if (Service.GetAnimation(NowPlayingKey) is not { } flight) return;
            if (to() is { } target)
            {
                flight.Configuration = new DirectConnectedAnimationConfiguration();
                flight.TryStart(target);
            }
            else flight.Cancel();
        }, Microsoft.UI.Dispatching.DispatcherQueuePriority.Low);
    }

    /// <summary>The new page comes in (<paramref name="page"/> is the page's host, laid out at its full size): slid in from
    /// the side of the tab order, drilled in, or faded.</summary>
    public static void Enter(UIElement page, PageViewModel? from, PageViewModel to, NavigationMove move)
    {
        Uses.GetOrCreateValue(page).Value++;
        var visual = ElementCompositionPreview.GetElementVisual(page);
        var compositor = visual.Compositor;
        visual.StopAnimation("Opacity");
        ElementCompositionPreview.SetIsTranslationEnabled(page, true);
        visual.StopAnimation("Translation.X");
        visual.StopAnimation("Scale");
        // The start state before the page's first frame, so it never shows whole and then dips.
        visual.Opacity = 0;
        if (!Animates)
        {
            Fade(visual, compositor, FadeOnly, TimeSpan.Zero);
            return;
        }
        var back = move == NavigationMove.Back;
        if (from is { IsSectionRoot: true } && to is { IsSectionRoot: true } && from.LitSection is { } a && to.LitSection is { } b && a != b)
        {
            Slide(visual, compositor, b > a ? SlideDistance : -SlideDistance);
            return;
        }
        if (!back && move == NavigationMove.Push && CoverFlying)
        {
            // The cover flies; the rest of the page fades in behind it.
            Fade(visual, compositor, Duration, TimeSpan.FromMilliseconds(60));
            return;
        }
        Drill(page, visual, compositor, back ? 1.04f : 0.92f);
    }

    /// <summary>
    /// The page being left stays drawn in its host under the new page and fades out with the new page's fade-in, then
    /// goes: there is never an empty frame.
    /// </summary>
    public static void Leave(Microsoft.UI.Xaml.Controls.ContentControl host)
    {
        var uses = Uses.GetOrCreateValue(host);
        var use = ++uses.Value;
        var visual = ElementCompositionPreview.GetElementVisual(host);
        var compositor = visual.Compositor;
        visual.StopAnimation("Opacity");
        visual.Opacity = 1;
        var fade = compositor.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(0, 1);
        fade.InsertKeyFrame(1, 0);
        fade.Duration = Animates ? Outgoing : FadeOnly;
        var batch = compositor.CreateScopedBatch(CompositionBatchTypes.Animation);
        visual.StartAnimation("Opacity", fade);
        batch.End();
        // Entering the host again stops the fade, which completes the batch: the page now in it stays.
        batch.Completed += (_, _) => Threading.Dispatcher.UIThread.Run(() =>
        {
            if (uses.Value == use) host.Content = null;
        });
    }

    /// <summary>Now Playing's wash fades in with the cover.</summary>
    public static void FadeIn(UIElement element)
    {
        var visual = ElementCompositionPreview.GetElementVisual(element);
        Fade(visual, visual.Compositor, Animates ? Duration : FadeOnly, TimeSpan.Zero);
    }

    private static ConnectedAnimationService Service => ConnectedAnimationService.GetForCurrentView();

    private static CubicBezierEasingFunction Decelerate(Compositor compositor) =>
        compositor.CreateCubicBezierEasingFunction(new(0.1f, 0.9f), new(0.2f, 1f));

    private static void Fade(Visual visual, Compositor compositor, TimeSpan duration, TimeSpan delay)
    {
        var fade = compositor.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(0, 0);
        fade.InsertKeyFrame(1, 1, Decelerate(compositor));
        fade.Duration = duration;
        fade.DelayTime = delay;
        fade.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
        visual.StartAnimation("Opacity", fade);
    }

    private static void Slide(Visual visual, Compositor compositor, float from)
    {
        Fade(visual, compositor, Duration, TimeSpan.Zero);
        var slide = compositor.CreateScalarKeyFrameAnimation();
        slide.InsertKeyFrame(0, from);
        slide.InsertKeyFrame(1, 0, Decelerate(compositor));
        slide.Duration = Duration;
        visual.StartAnimation("Translation.X", slide);
    }

    private static void Drill(UIElement page, Visual visual, Compositor compositor, float from)
    {
        var size = page.ActualSize;
        visual.CenterPoint = new System.Numerics.Vector3(size.X / 2, size.Y / 2, 0);
        Fade(visual, compositor, Duration, TimeSpan.Zero);
        var scale = compositor.CreateVector3KeyFrameAnimation();
        scale.InsertKeyFrame(0, new System.Numerics.Vector3(from, from, 1));
        scale.InsertKeyFrame(1, System.Numerics.Vector3.One, Decelerate(compositor));
        scale.Duration = Duration;
        visual.StartAnimation("Scale", scale);
    }
}
