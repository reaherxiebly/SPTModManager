# 模组网页的测试程序集

`mod_pages.rs` 的单元测试用。都是自己写的空壳，不含任何模组的代码，用 .NET SDK 9 编译（`FrameworkReference` 是 `Microsoft.AspNetCore.App`）。

引用的 `SPTarkov.Server.Web` 也是空壳，只有两个接口：

```csharp
namespace SPTarkov.Server.Web { public interface IModWebMetadata {} public interface IModBlazorMetadata { string? WWWRootUrl { get; } string? HomePage { get; } string? HomePageDescription { get; } } }
```

`pages-41.dll`：SPT 4.1 的写法，首页写在 `HomePage`

```csharp
using Microsoft.AspNetCore.Components; using SPTarkov.Server.Web;
public record ModMetadata : IModBlazorMetadata { public string ModGuid { get; init; } = "com.demo.pages"; public string? WWWRootUrl { get; init; } public string? HomePage { get; init; } = "/demopages"; public string? HomePageDescription { get; init; } = "Configure Demo"; }
[Route("/demopages")] public class Home : ComponentBase {} [Route("/a")] public class Other : ComponentBase {}
```

`pages-40.dll`：SPT 4.0 的写法，只有页面路由

```csharp
using Microsoft.AspNetCore.Components; using SPTarkov.Server.Web;
public record ModMetadata : IModWebMetadata { public string Name { get; init; } = "Old"; }
[Route("/oldpages/items/{Id}")] public class Item : ComponentBase {} [Route("/oldpages/items")] public class Items : ComponentBase {} [Route("/oldpages")] public class Home : ComponentBase {}
[Microsoft.AspNetCore.Mvc.Route("/api")] public class Api : Microsoft.AspNetCore.Mvc.ControllerBase {}
```

`pages-hidden.dll`：有页面，但首页留空

```csharp
using SPTarkov.Server.Web;
public record ModMetadata : IModBlazorMetadata { string? IModBlazorMetadata.WWWRootUrl => null; string? IModBlazorMetadata.HomePage { get; } = null; string? IModBlazorMetadata.HomePageDescription => null; }
[Microsoft.AspNetCore.Components.Route("/hidden")] public class Hidden : Microsoft.AspNetCore.Components.ComponentBase {}
```
